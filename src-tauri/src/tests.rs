// ════════════════════════════════════════════════════════════════════════════
//  MESA CHEIA - suíte de integração
//
//  Cada teste simula um gesto real de um operador: criar um torneio, inscrever
//  equipas, atribuir mesas, lançar resultados, corrigir um erro, mudar as
//  regras a meio, exportar, reiniciar. Os comentários dizem o que está a ser
//  simulado; os asserts dizem o que o backend tem de garantir.
//
//  Correr:            cargo test
//  Ver os nomes:      cargo test -- --list
//  Uma secção:        cargo test scoring_
//  Um cenário:        cargo test e2e_
// ════════════════════════════════════════════════════════════════════════════

use crate::commands::*;
use crate::db::{self, AppDb, DbError};
use crate::engine::{self, Match, Player, Team};
use crate::presets::{self, TEAM_SIZE_MAX, TEAM_SIZE_MIN};
use crate::scoring::{ScoreMode, ScoreUnit, Scoring, ScoringPatch, Victory, POINTS_MAX, SCORE_MAX};
use rusqlite::{params, Connection};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

// ════════════════════════════════════════════════════════════════════════════
//  00 - FIXTURES
//  Uma base de dados em memória por teste, com as migrações reais aplicadas.
//  Nada é mockado: os testes atravessam exatamente o mesmo SQL da app.
// ════════════════════════════════════════════════════════════════════════════

fn db() -> AppDb {
    let mut c = Connection::open_in_memory().unwrap();
    c.execute_batch("PRAGMA foreign_keys = ON").unwrap();
    AppDb::run_migrations_on(&mut c).unwrap();
    AppDb { conn: Arc::new(Mutex::new(c)) }
}

fn with<F, R>(d: &AppDb, f: F) -> R
where F: FnOnce(&Connection) -> R {
    f(&d.conn.lock().unwrap())
}

fn tmp_dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("mc-test-{}-{}", tag, uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Cria um torneio como o Setup.tsx faz: preset + tamanho + régua opcional.
fn create(c: &Connection, preset: &str, size: Option<u32>, patch: Option<ScoringPatch>) -> Tournament {
    create_tournament_impl(c, CreateTournamentInput {
        preset_id: preset.into(), name: "Taça".into(), mode: None,
        target_wins: None, team_size: size, scoring: patch, extra_config: None,
    }).unwrap()
}

fn create_free(c: &Connection, preset: &str, size: Option<u32>) -> Tournament {
    create(c, preset, size, Some(ScoringPatch { mode: Some(ScoreMode::Free), ..Default::default() }))
}

/// Torneio inserido à mão - para testar estados que a UI não deixa alcançar
/// (ex.: um torneio já "running" sem jogos, ou uma equipa com estatísticas fixas).
fn mk(c: &Connection, mode: &str, status: &str, size: u32, s: &Scoring) -> i64 {
    mk_at(c, mode, status, size, s, 0)
}

fn mk_at(c: &Connection, mode: &str, status: &str, size: u32, s: &Scoring, created: i64) -> i64 {
    let mut cfg = serde_json::json!({ "team_size": size });
    s.write_json(cfg.as_object_mut().unwrap());
    c.execute(
        "INSERT INTO tournaments (preset_id,name,mode,status,config_json,created_at,seed)
         VALUES ('p','T',?1,?2,?3,?4,1)",
        params![mode, status, cfg.to_string(), created],
    ).unwrap();
    c.last_insert_rowid()
}

fn person(c: &Connection, tid: i64, name: &str) -> i64 {
    c.execute("INSERT INTO players (tournament_id,name) VALUES (?1,?2)", params![tid, name]).unwrap();
    c.last_insert_rowid()
}

fn people(c: &Connection, tid: i64, n: usize) -> Vec<i64> {
    (1..=n).map(|i| person(c, tid, &format!("P{}", i))).collect()
}

/// Equipa inserida à mão, com team_members preenchidos (fonte de verdade).
fn team(c: &Connection, tid: i64, ids: &[i64]) -> i64 {
    named_team(c, tid, ids, None)
}

fn named_team(c: &Connection, tid: i64, ids: &[i64], label: Option<&str>) -> i64 {
    c.execute(
        "INSERT INTO teams (tournament_id,name,player_a_id,player_b_id,round_formed)
         VALUES (?1,?2,?3,?4,1)",
        params![tid, label, ids[0], ids.get(1).copied()],
    ).unwrap();
    let id = c.last_insert_rowid();
    for (i, p) in ids.iter().enumerate() {
        c.execute("INSERT INTO team_members (team_id,player_id,slot) VALUES (?1,?2,?3)",
            params![id, p, (i + 1) as i64]).unwrap();
    }
    id
}

/// Inscreve uma equipa pela API real (cria pessoas + equipa + auditoria).
fn api_team(c: &Connection, tid: i64, n: usize, label: &str) -> TeamWithPlayers {
    let names: Vec<String> = (1..=n).map(|i| format!("{}{}", label, i)).collect();
    add_team_impl(c, tid, names, Some(label.into())).unwrap()
}

/// Jogo em qualquer estado. `table_no` começa sempre a 0, como no arranque real.
fn game(c: &Connection, tid: i64, round: u32, a: i64, b: Option<i64>, st: &str) -> i64 {
    c.execute(
        "INSERT INTO matches (tournament_id,round,table_no,team_a_id,team_b_id,status)
         VALUES (?1,?2,0,?3,?4,?5)",
        params![tid, round, a, b, st],
    ).unwrap();
    c.last_insert_rowid()
}

fn bracket_game(c: &Connection, tid: i64, round: u32, pos: u32, a: i64, b: Option<i64>, st: &str) -> i64 {
    c.execute(
        "INSERT INTO matches (tournament_id,round,bracket_position,table_no,team_a_id,team_b_id,status)
         VALUES (?1,?2,?3,0,?4,?5,?6)",
        params![tid, round, pos, a, b, st],
    ).unwrap();
    c.last_insert_rowid()
}

/// draft → mesa → pending → iniciar → playing.
fn live(c: &Connection, mid: i64, table: i64) {
    assign_table_impl(c, mid, table).unwrap();
    start_match_impl(c, mid).unwrap();
}

/// Ciclo completo de uma partida, do rascunho ao resultado.
fn play(c: &Connection, mid: i64, table: i64, a: u32, b: u32) {
    live(c, mid, table);
    result(c, mid, a, b);
}

/// Só o lançamento - exige que a partida já esteja "playing".
fn result(c: &Connection, mid: i64, a: u32, b: u32) {
    register_result_impl(c, RegisterResultInput {
        match_id: mid, result_type: "manual".into(), winner: None,
        score_a: Some(a), score_b: Some(b),
    }).unwrap();
}

fn scores(c: &Connection, mid: i64) -> (u32, u32) {
    c.query_row(&format!("SELECT score_a, score_b FROM matches WHERE id={}", mid), [],
        |r| Ok((r.get(0)?, r.get(1)?))).unwrap()
}

fn match_row(c: &Connection, mid: i64) -> Match {
    c.query_row(
        &format!("SELECT id,tournament_id,round,table_no,bracket_position,team_a_id,team_b_id,
                  score_a,score_b,result_type,status,started_at,finished_at,assigned_at
                  FROM matches WHERE id={}", mid), [],
        |r| Ok(Match {
            id: r.get(0)?, tournament_id: r.get(1)?, round: r.get(2)?, table_no: r.get(3)?,
            bracket_position: r.get(4)?, team_a_id: r.get(5)?, team_b_id: r.get(6)?,
            score_a: r.get(7)?, score_b: r.get(8)?, result_type: r.get(9)?, status: r.get(10)?,
            started_at: r.get(11)?, finished_at: r.get(12)?, assigned_at: r.get(13)?,
        }),
    ).unwrap()
}

fn team_row(c: &Connection, id: i64) -> Team {
    c.query_row(
        &format!("SELECT id,tournament_id,name,player_a_id,player_b_id,round_formed,
                  wins,losses,draws,points_for,points_against FROM teams WHERE id={}", id), [],
        |r| Ok(Team {
            id: r.get(0)?, tournament_id: r.get(1)?, name: r.get(2)?, player_a_id: r.get(3)?,
            player_b_id: r.get(4)?, round_formed: r.get(5)?, wins: r.get(6)?, losses: r.get(7)?,
            draws: r.get(8)?, points_for: r.get(9)?, points_against: r.get(10)?,
        }),
    ).unwrap()
}

fn player_row(c: &Connection, id: i64) -> Player {
    c.query_row(
        &format!("SELECT id,tournament_id,name,wins,losses,draws,points_for,points_against
                  FROM players WHERE id={}", id), [],
        |r| Ok(Player {
            id: r.get(0)?, tournament_id: r.get(1)?, name: r.get(2)?, wins: r.get(3)?,
            losses: r.get(4)?, draws: r.get(5)?, points_for: r.get(6)?, points_against: r.get(7)?,
        }),
    ).unwrap()
}

/// (V, E, D, marcados, sofridos) de uma equipa.
fn stats(c: &Connection, id: i64) -> (u32, u32, u32, u32, u32) {
    c.query_row(
        &format!("SELECT wins,draws,losses,points_for,points_against FROM teams WHERE id={}", id), [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
    ).unwrap()
}

fn pstats(c: &Connection, id: i64) -> (u32, u32, u32, u32, u32) {
    c.query_row(
        &format!("SELECT wins,draws,losses,points_for,points_against FROM players WHERE id={}", id), [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
    ).unwrap()
}

fn count(c: &Connection, sql: &str) -> i64 {
    c.query_row(sql, [], |r| r.get(0)).unwrap()
}

fn match_status(c: &Connection, mid: i64) -> String {
    c.query_row(&format!("SELECT status FROM matches WHERE id={}", mid), [], |r| r.get(0)).unwrap()
}

fn tourn_status(c: &Connection, tid: i64) -> String {
    c.query_row(&format!("SELECT status FROM tournaments WHERE id={}", tid), [], |r| r.get(0)).unwrap()
}

fn members_of(c: &Connection, team_id: i64) -> Vec<i64> {
    let mut s = c.prepare(&format!(
        "SELECT player_id FROM team_members WHERE team_id={} ORDER BY slot", team_id)).unwrap();
    let rows = s.query_map([], |r| r.get::<_, i64>(0)).unwrap();
    rows.collect::<Result<_, _>>().unwrap()
}

fn patch_of(s: &Scoring) -> ScoringPatch {
    ScoringPatch {
        unit: Some(s.unit), mode: Some(s.mode), target: Some(s.target),
        allow_draws: Some(s.allow_draws), win_points: Some(s.win_points),
        draw_points: Some(s.draw_points), loss_points: Some(s.loss_points),
        victory: Some(s.victory), target_wins: Some(s.target_wins),
    }
}

fn empty_patch() -> TournamentPatch {
    TournamentPatch { name: None, mode: None, team_size: None, target_wins: None,
        scoring: None, extra_config: None }
}

fn expect_validation<T: std::fmt::Debug>(r: Result<T, DbError>, needle: &str) {
    match r {
        Err(DbError::Validation(m)) =>
            assert!(m.contains(needle), "mensagem {:?} não contém {:?}", m, needle),
        other => panic!("esperava Validation com {:?}, obtive {:?}", needle, other),
    }
}

fn expect_not_found<T: std::fmt::Debug>(r: Result<T, DbError>) {
    assert!(matches!(r, Err(DbError::NotFound)), "esperava NotFound, obtive {:?}", r);
}

// ════════════════════════════════════════════════════════════════════════════
//  01 - CATÁLOGO DE FORMATOS
//  O ecrã "Novo torneio" lista presets. Nenhum pode nascer inválido.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn catalogue_every_preset_is_self_consistent() {
    // Simula abrir o catálogo: cada cartão tem de ser criável sem erro.
    for p in presets::all() {
        p.scoring.validate(&p.mode).unwrap_or_else(|e| panic!("{}: {}", p.id, e));
        let (lo, hi) = presets::size_bounds(&p.mode);
        assert!(p.team_size >= lo && p.team_size <= hi, "{} fora dos limites", p.id);
        assert!(!p.name.is_empty() && !p.description.is_empty() && !p.icon.is_empty());
        assert!(matches!(p.registration.as_str(), "teams" | "individual"));
    }
}

#[test]
fn catalogue_ids_are_unique() {
    let all = presets::all();
    let ids: HashSet<&str> = all.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids.len(), all.len());
}

#[test]
fn catalogue_describes_formats_not_sports() {
    // Os presets são formatos de jogo; o desporto entra pela régua de pontuação.
    for p in presets::all() {
        assert!(!p.name.to_lowercase().contains("sueca"), "{} ainda tem nome de desporto", p.id);
        assert!(!p.name.to_lowercase().contains("futebol"), "{} ainda tem nome de desporto", p.id);
    }
}

#[test]
fn catalogue_legacy_ids_still_resolve() {
    // Torneios antigos guardam preset_id velho - os links não podem partir.
    for (old, new) in [
        ("sueca_fixed_pairs", "fixed_teams"),
        ("sueca_random_once", "draw_once"),
        ("sueca_rotating", "rotating"),
        ("futebol_knockout", "knockout"),
        ("liga_simples", "league"),
        ("eliminacao_generica", "duel"),
        ("eliminacao_direta", "duel"),
    ] {
        assert_eq!(presets::resolve(old).unwrap().id, new, "alias {}", old);
    }
}

#[test]
fn catalogue_unknown_id_is_rejected() {
    assert!(presets::resolve("formato_que_nao_existe").is_none());
    assert!(presets::resolve("").is_none());
}

#[test]
fn catalogue_mode_classification_matches_engine() {
    assert!(presets::is_individual("random_once"));
    assert!(presets::is_individual("rotating"));
    assert!(!presets::is_individual("fixed_pairs"));
    assert!(!presets::is_individual("knockout"));
    assert!(presets::is_closed("knockout"));
    assert!(presets::is_closed("league"));
    assert!(!presets::is_closed("fixed_pairs"));
}

#[test]
fn catalogue_individual_formats_need_at_least_two_per_team() {
    // Não faz sentido "sortear equipas de 1 pessoa".
    assert_eq!(presets::size_bounds("rotating"), (2, TEAM_SIZE_MAX));
    assert_eq!(presets::size_bounds("random_once"), (2, TEAM_SIZE_MAX));
    assert_eq!(presets::size_bounds("fixed_pairs"), (TEAM_SIZE_MIN, TEAM_SIZE_MAX));
    assert_eq!(presets::size_bounds("knockout"), (TEAM_SIZE_MIN, TEAM_SIZE_MAX));
    assert_eq!(presets::size_bounds("league"), (TEAM_SIZE_MIN, TEAM_SIZE_MAX));
}

#[test]
fn catalogue_covers_the_whole_size_range() {
    // 1v1 (duel) até 11v11 (futebol) têm de existir como pontos de partida.
    let all = presets::all();
    assert!(all.iter().any(|p| p.team_size == 1));
    assert!(all.iter().any(|p| p.team_size == 2));
    assert!(all.iter().any(|p| p.team_size >= 5));
    assert!(all.iter().any(|p| p.scoring.mode == ScoreMode::Split));
    assert!(all.iter().any(|p| p.scoring.mode == ScoreMode::Race));
    assert!(all.iter().any(|p| p.scoring.mode == ScoreMode::Free));
    assert!(all.iter().any(|p| p.scoring.unit == ScoreUnit::Player));
}

// ════════════════════════════════════════════════════════════════════════════
//  02 - RÉGUA DE PONTUAÇÃO (unidade, fecho do jogo, tabela, fecho do torneio)
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn scoring_constructors_have_sane_defaults() {
    let f = Scoring::free();
    assert_eq!((f.unit, f.mode), (ScoreUnit::Team, ScoreMode::Free));
    assert_eq!((f.win_points, f.draw_points, f.loss_points), (3, 1, 0));
    assert!(!f.allow_draws);
    assert_eq!(f.victory, Victory::Wins);

    let s = Scoring::sueca();
    assert_eq!(s.mode, ScoreMode::Split);
    assert_eq!(s.target, 120);
    assert_eq!((s.win_points, s.draw_points, s.loss_points), (1, 0, 0));

    let r = Scoring::race(11);
    assert_eq!((r.mode, r.target), (ScoreMode::Race, 11));

    let p = Scoring::per_player();
    assert_eq!(p.unit, ScoreUnit::Player);
    assert!(p.allow_draws);

    assert_eq!(Scoring::default(), Scoring::free());
}

#[test]
fn scoring_split_is_always_counted_per_team() {
    // Um "bolo" de 120 pontos não se divide por pessoa - acoplamento estrutural.
    let mut s = Scoring { unit: ScoreUnit::Player, mode: ScoreMode::Split, ..Scoring::sueca() };
    s.normalize("league");
    assert_eq!(s.unit, ScoreUnit::Team);
}

#[test]
fn scoring_knockout_never_allows_draws() {
    // Alguém tem de passar à ronda seguinte.
    let mut s = Scoring { allow_draws: true, ..Scoring::free() };
    s.normalize("knockout");
    assert!(!s.allow_draws);
}

#[test]
fn scoring_closed_formats_ignore_the_victory_target() {
    // Eliminatória fecha na final; liga fecha quando o calendário acaba.
    for mode in ["knockout", "league"] {
        let mut s = Scoring { victory: Victory::Rounds, ..Scoring::free() };
        s.normalize(mode);
        assert_eq!(s.victory, Victory::Wins);
    }
}

#[test]
fn scoring_open_formats_keep_the_chosen_victory() {
    let mut s = Scoring { victory: Victory::Points, ..Scoring::free() };
    s.normalize("fixed_pairs");
    assert_eq!(s.victory, Victory::Points);
}

#[test]
fn scoring_rejects_out_of_range_game_target() {
    for bad in [0u32, SCORE_MAX + 1] {
        let s = Scoring { mode: ScoreMode::Race, target: bad, ..Scoring::free() };
        expect_validation(s.validate("fixed_pairs"), "alvo do jogo");
    }
}

#[test]
fn scoring_free_mode_ignores_the_game_target() {
    // Marcador livre não tem alvo - o campo pode ficar com lixo sem partir nada.
    let s = Scoring { mode: ScoreMode::Free, target: 0, ..Scoring::free() };
    assert!(s.validate("fixed_pairs").is_ok());
}

#[test]
fn scoring_rejects_out_of_range_tournament_target() {
    for bad in [0u32, SCORE_MAX + 1] {
        let s = Scoring { target_wins: bad, ..Scoring::free() };
        expect_validation(s.validate("fixed_pairs"), "alvo do torneio");
    }
}

#[test]
fn scoring_rejects_points_above_the_cap() {
    let s = Scoring { win_points: POINTS_MAX + 1, ..Scoring::free() };
    expect_validation(s.validate("league"), "pontos por vitória");
}

#[test]
fn scoring_points_must_obey_win_ge_draw_ge_loss() {
    let s = Scoring { win_points: 1, draw_points: 3, ..Scoring::free() };
    expect_validation(s.validate("league"), "vitória ≥ empate");
    let s = Scoring { win_points: 3, draw_points: 0, loss_points: 1, ..Scoring::free() };
    expect_validation(s.validate("league"), "vitória ≥ empate");
}

#[test]
fn scoring_winning_must_be_worth_more_than_losing() {
    let s = Scoring { win_points: 0, draw_points: 0, loss_points: 0, ..Scoring::free() };
    expect_validation(s.validate("league"), "Ganhar tem de valer mais");
}

#[test]
fn scoring_accepts_unusual_but_coherent_tables() {
    // 5/2/1 é válido - o criador pode inventar a sua tabela.
    let s = Scoring { win_points: 5, draw_points: 2, loss_points: 1, ..Scoring::free() };
    assert!(s.validate("league").is_ok());
    assert_eq!(s.points(2, 1, 3), 10 + 2 + 3);
}

#[test]
fn scoring_rejects_split_counted_per_person() {
    let s = Scoring { unit: ScoreUnit::Player, mode: ScoreMode::Split, ..Scoring::sueca() };
    expect_validation(s.validate("league"), "por equipa");
}

#[test]
fn scoring_rejects_draws_in_knockout() {
    let s = Scoring { allow_draws: true, ..Scoring::free() };
    expect_validation(s.validate("knockout"), "Eliminatória");
}

#[test]
fn scoring_per_player_multiplies_by_the_roster() {
    let s = Scoring::per_player();
    assert_eq!(s.total(3, 5), 15);
    assert_eq!(s.total(3, 1), 3);
    assert_eq!(s.total(3, 0), 3); // plantel vazio nunca multiplica por zero
}

#[test]
fn scoring_per_team_never_multiplies() {
    let s = Scoring::free();
    assert_eq!(s.total(7, 11), 7);
}

#[test]
fn scoring_total_saturates_instead_of_overflowing() {
    let s = Scoring::per_player();
    assert_eq!(s.total(SCORE_MAX, 11), SCORE_MAX * 11);
    assert_eq!(s.total(u32::MAX, 11), u32::MAX);
}

#[test]
fn scoring_rejects_raw_scores_above_the_cap() {
    let s = Scoring::free();
    expect_validation(s.resolve(SCORE_MAX + 1, 0, 1, 1, "league"), "no máximo");
    expect_validation(s.resolve(0, SCORE_MAX + 1, 1, 1, "league"), "no máximo");
}

#[test]
fn scoring_split_requires_the_whole_pool() {
    let s = Scoring::sueca();
    expect_validation(s.resolve(70, 40, 2, 2, "fixed_pairs"), "somar 120");
    expect_validation(s.resolve(80, 60, 2, 2, "fixed_pairs"), "somar 120");
    assert_eq!(s.resolve(70, 50, 2, 2, "fixed_pairs").unwrap(), (70, 50));
    assert_eq!(s.resolve(120, 0, 2, 2, "fixed_pairs").unwrap(), (120, 0));
}

#[test]
fn scoring_split_works_with_any_total() {
    // O total fixo não é hardcoded a 120 - pode ser 40, 60, 200, ímpar…
    for total in [1u32, 40, 60, 121, 200, 999] {
        let s = Scoring { mode: ScoreMode::Split, target: total, allow_draws: true, ..Scoring::sueca() };
        assert_eq!(s.resolve(total, 0, 1, 1, "league").unwrap(), (total, 0));
        expect_validation(s.resolve(total, 1, 1, 1, "league"), "somar");
    }
}

#[test]
fn scoring_race_needs_exactly_one_side_at_the_target() {
    let s = Scoring::race(11);
    expect_validation(s.resolve(8, 6, 1, 1, "knockout"), "chegar a 11");
    expect_validation(s.resolve(11, 11, 1, 1, "knockout"), "Só um lado");
    expect_validation(s.resolve(12, 13, 1, 1, "knockout"), "Só um lado");
    assert_eq!(s.resolve(11, 7, 1, 1, "knockout").unwrap(), (11, 7));
    assert_eq!(s.resolve(13, 9, 1, 1, "knockout").unwrap(), (13, 9)); // overshoot permitido
}

#[test]
fn scoring_race_target_is_configurable() {
    for target in [1u32, 5, 11, 21, 30, 999] {
        let s = Scoring::race(target);
        assert!(s.resolve(target, 0, 1, 1, "knockout").is_ok());
        expect_validation(s.resolve(target - 1, 0, 1, 1, "knockout"), "chegar a");
    }
}

#[test]
fn scoring_free_accepts_any_margin() {
    let s = Scoring::free();
    for (a, b) in [(0u32, 1u32), (7, 0), (999, 998), (3, 12)] {
        assert_eq!(s.resolve(a, b, 1, 1, "league").unwrap(), (a, b));
    }
}

#[test]
fn scoring_draws_are_blocked_when_switched_off() {
    let s = Scoring::free();
    expect_validation(s.resolve(2, 2, 1, 1, "league"), "Empates");
    expect_validation(s.resolve(2, 2, 1, 1, "knockout"), "Eliminatória");
}

#[test]
fn scoring_draws_pass_when_switched_on() {
    let s = Scoring { allow_draws: true, ..Scoring::free() };
    assert_eq!(s.resolve(2, 2, 1, 1, "league").unwrap(), (2, 2));
}

#[test]
fn scoring_per_player_resolves_to_team_totals() {
    // O operador escreve 2 e 1; com plantéis de 3, o jogo fica 6-3.
    let s = Scoring::per_player();
    assert_eq!(s.resolve(2, 1, 3, 3, "league").unwrap(), (6, 3));
    // Plantéis de tamanhos diferentes são suportados.
    assert_eq!(s.resolve(2, 1, 5, 3, "league").unwrap(), (10, 3));
}

#[test]
fn scoring_per_player_draws_compare_totals_not_raw() {
    // 2×3 = 6 e 3×2 = 6 → empate real, mesmo com números lançados diferentes.
    let s = Scoring::per_player();
    assert_eq!(s.resolve(2, 3, 3, 2, "league").unwrap(), (6, 6));
}

#[test]
fn scoring_points_use_the_configured_table() {
    let s = Scoring { win_points: 5, draw_points: 2, loss_points: 1, ..Scoring::free() };
    assert_eq!(s.points(3, 2, 1), 15 + 4 + 1);
    assert_eq!(s.points(0, 0, 0), 0);
}

#[test]
fn scoring_points_saturate() {
    let s = Scoring { win_points: POINTS_MAX, ..Scoring::free() };
    assert_eq!(s.points(u32::MAX, 0, 0), u32::MAX);
}

#[test]
fn scoring_points_expression_matches_the_table() {
    let s = Scoring { win_points: 4, draw_points: 2, loss_points: 1, ..Scoring::free() };
    assert_eq!(s.points_expr(), "(wins * 4 + draws * 2 + losses * 1)");
}

#[test]
fn scoring_patch_applies_only_the_fields_present() {
    let mut s = Scoring::free();
    s.apply(&ScoringPatch { win_points: Some(7), ..Default::default() });
    assert_eq!(s.win_points, 7);
    assert_eq!(s.draw_points, 1); // intacto
    assert_eq!(s.mode, ScoreMode::Free);
}

#[test]
fn scoring_empty_patch_changes_nothing() {
    let p = ScoringPatch::default();
    assert!(p.is_empty());
    let mut s = Scoring::sueca();
    let before = s.clone();
    s.apply(&p);
    assert_eq!(s, before);
}

#[test]
fn scoring_patch_is_not_empty_when_any_field_is_set() {
    assert!(!ScoringPatch { target: Some(5), ..Default::default() }.is_empty());
    assert!(!ScoringPatch { allow_draws: Some(false), ..Default::default() }.is_empty());
    assert!(!ScoringPatch { victory: Some(Victory::Rounds), ..Default::default() }.is_empty());
}

#[test]
fn scoring_legacy_sueca_config_is_upgraded() {
    // Torneio criado antes da régua nova: config só tem {"scoring":"sueca"}.
    let v = serde_json::json!({ "scoring": "sueca" });
    let s = Scoring::from_json(&v, "fixed_pairs");
    assert_eq!(s.mode, ScoreMode::Split);
    assert_eq!(s.target, 120);
    assert_eq!(s.win_points, 1);
}

#[test]
fn scoring_legacy_closed_config_gets_a_league_table() {
    let s = Scoring::from_json(&serde_json::json!({}), "league");
    assert_eq!((s.win_points, s.draw_points, s.loss_points), (3, 1, 0));
    assert!(s.allow_draws);
    let s = Scoring::from_json(&serde_json::json!({}), "knockout");
    assert!(!s.allow_draws);
}

#[test]
fn scoring_explicit_table_beats_the_legacy_default() {
    let v = serde_json::json!({ "win_points": 5 });
    let s = Scoring::from_json(&v, "league");
    assert_eq!(s.win_points, 5);
}

#[test]
fn scoring_modern_config_is_read_verbatim() {
    let v = serde_json::json!({
        "score_unit": "player", "score_mode": "race", "score_target": 21,
        "allow_draws": true, "win_points": 2, "draw_points": 1, "loss_points": 0,
        "victory": "points", "target_wins": 50
    });
    let s = Scoring::from_json(&v, "fixed_pairs");
    assert_eq!(s.unit, ScoreUnit::Player);
    assert_eq!(s.mode, ScoreMode::Race);
    assert_eq!(s.target, 21);
    assert_eq!(s.victory, Victory::Points);
    assert_eq!(s.target_wins, 50);
    assert_eq!(s.win_points, 2);
}

#[test]
fn scoring_json_round_trip_is_lossless() {
    for mode in ["fixed_pairs", "random_once", "rotating", "knockout", "league"] {
        let mut original = Scoring {
            unit: ScoreUnit::Team, mode: ScoreMode::Race, target: 21,
            allow_draws: false, win_points: 4, draw_points: 2, loss_points: 1,
            victory: Victory::Points, target_wins: 33,
        };
        original.normalize(mode);
        let mut map = serde_json::Map::new();
        original.write_json(&mut map);
        let back = Scoring::from_json(&serde_json::Value::Object(map), mode);
        assert_eq!(original, back, "round trip em {}", mode);
    }
}

#[test]
fn scoring_unknown_enum_strings_fall_back_safely() {
    assert_eq!(crate::scoring::unit_of("team"), Some(ScoreUnit::Team));
    assert_eq!(crate::scoring::unit_of("player"), Some(ScoreUnit::Player));
    assert_eq!(crate::scoring::unit_of("banana"), None);
    assert_eq!(crate::scoring::mode_of("free"), Some(ScoreMode::Free));
    assert_eq!(crate::scoring::mode_of("race"), Some(ScoreMode::Race));
    assert_eq!(crate::scoring::mode_of("split"), Some(ScoreMode::Split));
    assert_eq!(crate::scoring::mode_of("banana"), None);
    assert_eq!(crate::scoring::victory_of("wins"), Some(Victory::Wins));
    assert_eq!(crate::scoring::victory_of("points"), Some(Victory::Points));
    assert_eq!(crate::scoring::victory_of("rounds"), Some(Victory::Rounds));
    assert_eq!(crate::scoring::victory_of("banana"), None);
}

#[test]
fn scoring_corrupt_config_does_not_panic() {
    let s = Scoring::from_json(&serde_json::json!("isto nem é um objeto"), "league");
    assert!(s.validate("league").is_ok());
}

// ════════════════════════════════════════════════════════════════════════════
//  03 - ENGINE (sorteio, emparelhamento, quadro, calendário)
// ════════════════════════════════════════════════════════════════════════════

fn eplayer(id: i64, wins: u32) -> Player {
    Player { id, tournament_id: 1, name: format!("p{}", id), wins, losses: 0, draws: 0,
        points_for: 0, points_against: 0 }
}

fn eteam(id: i64, wins: u32) -> Team {
    Team { id, tournament_id: 1, name: None, player_a_id: id, player_b_id: Some(id + 100),
        round_formed: Some(1), wins, losses: 0, draws: 0, points_for: 0, points_against: 0 }
}

#[test]
fn engine_shuffle_is_deterministic_per_seed() {
    // O mesmo torneio reiniciado sem novo sorteio tem de dar o mesmo quadro.
    let mut a: Vec<i32> = (0..30).collect();
    let mut b = a.clone();
    engine::shuffle(&mut a, 42);
    engine::shuffle(&mut b, 42);
    assert_eq!(a, b);
    engine::shuffle(&mut b, 43);
    assert_ne!(a, b);
}

#[test]
fn engine_shuffle_keeps_every_element() {
    let mut v: Vec<i32> = (0..50).collect();
    engine::shuffle(&mut v, 7);
    v.sort();
    assert_eq!(v, (0..50).collect::<Vec<_>>());
}

#[test]
fn engine_shuffle_handles_degenerate_sizes() {
    let mut empty: Vec<i32> = vec![];
    engine::shuffle(&mut empty, 1);
    let mut one = vec![9];
    engine::shuffle(&mut one, 1);
    assert_eq!(one, vec![9]);
}

#[test]
fn engine_canonical_pair_is_order_independent() {
    assert_eq!(engine::canonical(3, 7), engine::canonical(7, 3));
    assert_eq!(engine::canonical(5, 5), (5, 5));
}

#[test]
fn engine_league_points_are_three_and_one() {
    assert_eq!(engine::league_points(3, 2), 11);
    assert_eq!(engine::league_points(0, 0), 0);
    assert_eq!(engine::league_points(u32::MAX, u32::MAX), u32::MAX);
}

#[test]
fn engine_forms_teams_of_every_size() {
    // 22 pessoas: 11v11 dá 2 equipas, 5v5 dá 4 e sobram 2, 2v2 dá 11.
    let ps: Vec<Player> = (1..=22).map(|i| eplayer(i, 0)).collect();
    for (size, groups, loose) in [(1usize, 22usize, 0usize), (2, 11, 0), (5, 4, 2), (11, 2, 0)] {
        let (g, l) = engine::form_teams(&ps, size, 7, &HashSet::new());
        assert_eq!(g.len(), groups, "size {}", size);
        assert_eq!(l.len(), loose, "size {}", size);
        for grp in &g { assert_eq!(grp.len(), size); }
    }
}

#[test]
fn engine_form_teams_never_reuses_a_person() {
    let ps: Vec<Player> = (1..=24).map(|i| eplayer(i, 0)).collect();
    let (g, loose) = engine::form_teams(&ps, 4, 99, &HashSet::new());
    let mut seen = HashSet::new();
    for grp in g.iter().flatten().chain(loose.iter()) { assert!(seen.insert(*grp)); }
    assert_eq!(seen.len(), 24);
}

#[test]
fn engine_form_teams_avoids_repeated_partners() {
    // Rotação: só a dupla (1,2) ainda é permitida - tem de aparecer.
    let ps: Vec<Player> = (1..=8).map(|i| eplayer(i, 0)).collect();
    let mut avoid = HashSet::new();
    for a in 1..=8 { for b in (a + 1)..=8 { avoid.insert(engine::canonical(a, b)); } }
    avoid.remove(&engine::canonical(1, 2));
    let (g, _) = engine::form_teams(&ps, 2, 9, &avoid);
    assert!(g.iter().any(|grp| grp.contains(&1) && grp.contains(&2)));
}

#[test]
fn engine_form_teams_falls_back_when_every_partner_is_used() {
    // Todas as parcerias já aconteceram: não pode bloquear, tem de agrupar.
    let ps: Vec<Player> = (1..=6).map(|i| eplayer(i, 0)).collect();
    let mut avoid = HashSet::new();
    for a in 1..=6 { for b in (a + 1)..=6 { avoid.insert(engine::canonical(a, b)); } }
    let (g, loose) = engine::form_teams(&ps, 2, 3, &avoid);
    assert_eq!(g.len(), 3);
    assert!(loose.is_empty());
}

#[test]
fn engine_form_teams_with_size_zero_returns_everyone_loose() {
    let ps: Vec<Player> = (1..=4).map(|i| eplayer(i, 0)).collect();
    let (g, loose) = engine::form_teams(&ps, 0, 1, &HashSet::new());
    assert!(g.is_empty());
    assert_eq!(loose.len(), 4);
}

#[test]
fn engine_pair_groups_covers_all_and_byes_the_odd_one() {
    let groups = vec![vec![1i64, 2], vec![3, 4], vec![5, 6]];
    let (pairs, bye) = engine::pair_groups(&groups, &HashMap::new(), &HashSet::new());
    assert_eq!(pairs.len(), 1);
    assert!(bye.is_some());
}

#[test]
fn engine_pair_groups_matches_strongest_first() {
    // Suíço: quem vai ganhando defronta quem vai ganhando.
    let groups = vec![vec![1i64], vec![2], vec![3], vec![4]];
    let wins: HashMap<i64, u32> = [(1, 3), (2, 2), (3, 1), (4, 0)].into_iter().collect();
    let (pairs, _) = engine::pair_groups(&groups, &wins, &HashSet::new());
    assert_eq!(pairs[0], (vec![1], vec![2]));
    assert_eq!(pairs[1], (vec![3], vec![4]));
}

#[test]
fn engine_pair_by_level_covers_every_team_when_even() {
    let ts: Vec<Team> = (1..=8).map(|i| eteam(i, 0)).collect();
    let (pairs, bye) = engine::pair_by_level(&ts, &HashSet::new());
    assert_eq!(pairs.len(), 4);
    assert!(bye.is_none());
    let seen: HashSet<i64> = pairs.iter().flat_map(|(a, b)| [*a, *b]).collect();
    assert_eq!(seen.len(), 8);
}

#[test]
fn engine_pair_by_level_byes_one_when_odd() {
    let ts: Vec<Team> = (1..=7).map(|i| eteam(i, 0)).collect();
    let (pairs, bye) = engine::pair_by_level(&ts, &HashSet::new());
    assert_eq!(pairs.len(), 3);
    assert!(bye.is_some());
}

#[test]
fn engine_pair_by_level_avoids_rematches() {
    let ts = vec![eteam(1, 1), eteam(2, 1), eteam(3, 1), eteam(4, 1)];
    let mut played = HashSet::new();
    played.insert(engine::canonical(1, 2));
    let (pairs, _) = engine::pair_by_level(&ts, &played);
    for (a, b) in pairs { assert!(!played.contains(&engine::canonical(a, b))); }
}

#[test]
fn engine_pair_by_level_falls_back_when_everyone_already_met() {
    // Torneio longo: já não há confrontos inéditos, mas a ronda tem de sair.
    let ts: Vec<Team> = (1..=4).map(|i| eteam(i, 0)).collect();
    let mut played = HashSet::new();
    for a in 1..=4 { for b in (a + 1)..=4 { played.insert(engine::canonical(a, b)); } }
    let (pairs, _) = engine::pair_by_level(&ts, &played);
    assert_eq!(pairs.len(), 2);
}

#[test]
fn engine_bracket_rounds_follow_the_next_power_of_two() {
    for (n, rounds) in [(0usize, 0u32), (1, 0), (2, 1), (3, 2), (4, 2), (5, 3),
                        (8, 3), (9, 4), (16, 4), (17, 5), (32, 5)] {
        assert_eq!(engine::bracket_rounds(n), rounds, "n={}", n);
    }
}

#[test]
fn engine_bracket_slots_halve_each_round() {
    assert_eq!(engine::bracket_slots(8, 0), 0);
    assert_eq!(engine::bracket_slots(8, 1), 4);
    assert_eq!(engine::bracket_slots(8, 2), 2);
    assert_eq!(engine::bracket_slots(8, 3), 1);
    assert_eq!(engine::bracket_slots(8, 4), 0);
}

#[test]
fn engine_bracket_needs_two_participants() {
    assert!(engine::generate_bracket(&[]).is_empty());
    assert!(engine::generate_bracket(&[1]).is_empty());
}

#[test]
fn engine_bracket_power_of_two_has_no_byes() {
    for n in [2usize, 4, 8, 16] {
        let ids: Vec<i64> = (1..=n as i64).collect();
        let b = engine::generate_bracket(&ids);
        assert_eq!(b.len(), n / 2);
        assert!(b.iter().all(|m| m.winner_id.is_none()));
    }
}

#[test]
fn engine_bracket_byes_go_to_the_first_seeds() {
    let b = engine::generate_bracket(&[1, 2, 3]);
    assert_eq!(b.len(), 2);
    assert_eq!(b[0].winner_id, Some(1));
    assert_eq!(b[1].team_a_id, Some(2));
    assert_eq!(b[1].team_b_id, Some(3));
}

#[test]
fn engine_bracket_bye_count_is_always_the_padding() {
    for n in 2usize..=17 {
        let ids: Vec<i64> = (1..=n as i64).collect();
        let b = engine::generate_bracket(&ids);
        let byes = b.iter().filter(|m| m.winner_id.is_some()).count();
        assert_eq!(byes, n.next_power_of_two() - n, "n={}", n);
        assert_eq!(b.len(), n.next_power_of_two() / 2);
    }
}

#[test]
fn engine_round_robin_covers_every_pair_exactly_once() {
    for n in 2usize..=10 {
        let ids: Vec<i64> = (1..=n as i64).collect();
        let s = engine::generate_round_robin(&ids);
        let real: Vec<(i64, i64)> = s.iter()
            .filter_map(|(_, a, b)| b.map(|bb| engine::canonical(*a, bb))).collect();
        let unique: HashSet<_> = real.iter().copied().collect();
        assert_eq!(real.len(), n * (n - 1) / 2, "n={}", n);
        assert_eq!(unique.len(), real.len(), "n={} tem repetidos", n);
    }
}

#[test]
fn engine_round_robin_gives_one_bye_per_round_when_odd() {
    for n in [3usize, 5, 7, 9] {
        let ids: Vec<i64> = (1..=n as i64).collect();
        let s = engine::generate_round_robin(&ids);
        let byes = s.iter().filter(|(_, _, b)| b.is_none()).count();
        assert_eq!(byes, n, "n={}", n);
        let rounds: HashSet<u32> = s.iter().map(|(r, _, _)| *r).collect();
        assert_eq!(rounds.len(), n);
    }
}

#[test]
fn engine_round_robin_needs_two_participants() {
    assert!(engine::generate_round_robin(&[]).is_empty());
    assert!(engine::generate_round_robin(&[1]).is_empty());
}

#[test]
fn engine_propagation_is_a_noop_on_the_final() {
    // Simula lançar o resultado da final: não há ronda seguinte para preencher.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = mk(&c, "knockout", "running", 1, &Scoring::free());
    let a = team(&c, t, &[person(&c, t, "A")]);
    let b = team(&c, t, &[person(&c, t, "B")]);
    let m = bracket_game(&c, t, 1, 0, a, Some(b), "playing");
    assert!(engine::propagate_bracket_winner(&c, t, m, a).is_ok());
}

#[test]
fn engine_propagation_detects_a_broken_bracket() {
    // Integridade: se o jogo seguinte não existe, é erro - não se cria às escondidas.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = mk(&c, "knockout", "running", 1, &Scoring::free());
    let a = team(&c, t, &[person(&c, t, "A")]);
    let b = team(&c, t, &[person(&c, t, "B")]);
    let m = bracket_game(&c, t, 1, 0, a, Some(b), "playing");
    bracket_game(&c, t, 2, 9, 0, None, "draft"); // posição errada de propósito
    expect_validation(engine::propagate_bracket_winner(&c, t, m, a), "inconsistente");
}

#[test]
fn engine_propagation_fills_the_correct_slot() {
    // Jogo par → lado A do seguinte; jogo ímpar → lado B.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = mk(&c, "knockout", "running", 1, &Scoring::free());
    let ids: Vec<i64> = (1..=4).map(|i| team(&c, t, &[person(&c, t, &format!("P{}", i))])).collect();
    let m0 = bracket_game(&c, t, 1, 0, ids[0], Some(ids[1]), "playing");
    let m1 = bracket_game(&c, t, 1, 1, ids[2], Some(ids[3]), "playing");
    let next = bracket_game(&c, t, 2, 0, 0, None, "draft");
    engine::propagate_bracket_winner(&c, t, m0, ids[0]).unwrap();
    engine::propagate_bracket_winner(&c, t, m1, ids[3]).unwrap();
    let row = match_row(&c, next);
    assert_eq!(row.team_a_id, ids[0]);
    assert_eq!(row.team_b_id, Some(ids[3]));
}

// ════════════════════════════════════════════════════════════════════════════
//  04 - CRIAÇÃO DE TORNEIOS
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn create_every_preset_starts_in_registration() {
    let d = db();
    let c = d.conn.lock().unwrap();
    for p in presets::all() {
        let t = create(&c, &p.id, None, None);
        assert_eq!(t.status, "registration");
        assert_eq!(t.mode, p.mode);
        assert_eq!(t.preset_id, p.id);
        assert!(t.finished_at.is_none());
        assert!(t.created_at > 0);
        assert!(t.seed > 0);
    }
}

#[test]
fn create_stores_the_requested_team_size() {
    let d = db();
    let c = d.conn.lock().unwrap();
    for size in 1..=11 {
        let t = create(&c, "knockout", Some(size), None);
        assert!(t.config_json.contains(&format!("\"team_size\":{}", size)));
    }
}

#[test]
fn create_rejects_twelve_a_side() {
    let d = db();
    let c = d.conn.lock().unwrap();
    expect_validation(
        create_tournament_impl(&c, CreateTournamentInput {
            preset_id: "knockout".into(), name: "X".into(), mode: None, target_wins: None,
            team_size: Some(12), scoring: None, extra_config: None }),
        "entre 1 e 11");
}

#[test]
fn create_rejects_zero_a_side() {
    let d = db();
    let c = d.conn.lock().unwrap();
    expect_validation(
        create_tournament_impl(&c, CreateTournamentInput {
            preset_id: "knockout".into(), name: "X".into(), mode: None, target_wins: None,
            team_size: Some(0), scoring: None, extra_config: None }),
        "entre 1 e 11");
}

#[test]
fn create_rejects_solo_teams_in_a_draw_format() {
    let d = db();
    let c = d.conn.lock().unwrap();
    expect_validation(
        create_tournament_impl(&c, CreateTournamentInput {
            preset_id: "rotating".into(), name: "X".into(), mode: None, target_wins: None,
            team_size: Some(1), scoring: None, extra_config: None }),
        "entre 2 e 11");
}

#[test]
fn create_accepts_a_mode_override() {
    // O criador escolhe o cartão "Eliminatória" mas muda para Liga no Setup.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create_tournament_impl(&c, CreateTournamentInput {
        preset_id: "knockout".into(), name: "X".into(), mode: Some("league".into()),
        target_wins: None, team_size: Some(3), scoring: None, extra_config: None,
    }).unwrap();
    assert_eq!(t.mode, "league");
}

#[test]
fn create_rejects_an_unknown_mode() {
    let d = db();
    let c = d.conn.lock().unwrap();
    expect_validation(
        create_tournament_impl(&c, CreateTournamentInput {
            preset_id: "knockout".into(), name: "X".into(), mode: Some("banana".into()),
            target_wins: None, team_size: None, scoring: None, extra_config: None }),
        "Formato inválido");
}

#[test]
fn create_rejects_an_unknown_preset() {
    let d = db();
    let c = d.conn.lock().unwrap();
    expect_validation(
        create_tournament_impl(&c, CreateTournamentInput {
            preset_id: "nao_existe".into(), name: "X".into(), mode: None, target_wins: None,
            team_size: None, scoring: None, extra_config: None }),
        "Formato desconhecido");
}

#[test]
fn create_trims_and_validates_the_name() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create_tournament_impl(&c, CreateTournamentInput {
        preset_id: "duel".into(), name: "  Taça do Balcão  ".into(), mode: None,
        target_wins: None, team_size: None, scoring: None, extra_config: None,
    }).unwrap();
    assert_eq!(t.name, "Taça do Balcão");
}

#[test]
fn create_rejects_an_empty_name() {
    let d = db();
    let c = d.conn.lock().unwrap();
    for bad in ["", "   ", "\t\n"] {
        expect_validation(
            create_tournament_impl(&c, CreateTournamentInput {
                preset_id: "duel".into(), name: bad.into(), mode: None, target_wins: None,
                team_size: None, scoring: None, extra_config: None }),
            "vazio");
    }
}

#[test]
fn create_rejects_an_overlong_name() {
    let d = db();
    let c = d.conn.lock().unwrap();
    expect_validation(
        create_tournament_impl(&c, CreateTournamentInput {
            preset_id: "duel".into(), name: "a".repeat(101), mode: None, target_wins: None,
            team_size: None, scoring: None, extra_config: None }),
        "excede 100");
}

#[test]
fn create_accepts_exactly_one_hundred_characters() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create_tournament_impl(&c, CreateTournamentInput {
        preset_id: "duel".into(), name: "a".repeat(100), mode: None, target_wins: None,
        team_size: None, scoring: None, extra_config: None,
    }).unwrap();
    assert_eq!(t.name.chars().count(), 100);
}

#[test]
fn create_rejects_control_characters_in_the_name() {
    let d = db();
    let c = d.conn.lock().unwrap();
    expect_validation(
        create_tournament_impl(&c, CreateTournamentInput {
            preset_id: "duel".into(), name: "Taça\nMaluca".into(), mode: None, target_wins: None,
            team_size: None, scoring: None, extra_config: None }),
        "caracteres inválidos");
}

#[test]
fn create_accepts_accents_and_punctuation() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create_tournament_impl(&c, CreateTournamentInput {
        preset_id: "duel".into(), name: "Taça d'Água - 2026 (Café & Cia)".into(), mode: None,
        target_wins: None, team_size: None, scoring: None, extra_config: None,
    }).unwrap();
    assert!(t.name.contains("Água"));
}

#[test]
fn create_rejects_an_out_of_range_tournament_target() {
    let d = db();
    let c = d.conn.lock().unwrap();
    for bad in [0u32, 1000] {
        expect_validation(
            create_tournament_impl(&c, CreateTournamentInput {
                preset_id: "fixed_teams".into(), name: "X".into(), mode: None,
                target_wins: Some(bad), team_size: None, scoring: None, extra_config: None }),
            "alvo do torneio");
    }
}

#[test]
fn create_applies_the_scoring_patch_over_the_preset() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "knockout", Some(5), Some(ScoringPatch {
        mode: Some(ScoreMode::Race), target: Some(21), win_points: Some(5), ..Default::default()
    }));
    assert!(t.config_json.contains("\"score_mode\":\"race\""));
    assert!(t.config_json.contains("\"score_target\":21"));
    assert!(t.config_json.contains("\"win_points\":5"));
}

#[test]
fn create_normalises_the_scoring_for_the_mode() {
    // Pedir empates numa eliminatória é silenciosamente corrigido.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "knockout", Some(1), Some(ScoringPatch {
        allow_draws: Some(true), victory: Some(Victory::Rounds), ..Default::default()
    }));
    assert!(t.config_json.contains("\"allow_draws\":false"));
    assert!(t.config_json.contains("\"victory\":\"wins\""));
}

#[test]
fn create_rejects_an_incoherent_points_table() {
    let d = db();
    let c = d.conn.lock().unwrap();
    expect_validation(
        create_tournament_impl(&c, CreateTournamentInput {
            preset_id: "league".into(), name: "X".into(), mode: None, target_wins: None,
            team_size: None, extra_config: None,
            scoring: Some(ScoringPatch { win_points: Some(1), draw_points: Some(3), ..Default::default() }) }),
        "vitória ≥ empate");
}

#[test]
fn create_keeps_custom_extra_config() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create_tournament_impl(&c, CreateTournamentInput {
        preset_id: "duel".into(), name: "X".into(), mode: None, target_wins: None,
        team_size: None, scoring: None,
        extra_config: Some(serde_json::json!({ "venue": "Café Nogueirense", "rounds_break": 10 })),
    }).unwrap();
    assert!(t.config_json.contains("Café Nogueirense"));
    assert!(t.config_json.contains("rounds_break"));
}

#[test]
fn create_extra_config_cannot_override_the_ruler() {
    // A régua é escrita depois do extra - não há como injectar score_mode por lá.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create_tournament_impl(&c, CreateTournamentInput {
        preset_id: "duel".into(), name: "X".into(), mode: None, target_wins: None,
        team_size: None, scoring: None,
        extra_config: Some(serde_json::json!({ "score_mode": "split", "win_points": 99 })),
    }).unwrap();
    assert!(t.config_json.contains("\"score_mode\":\"race\""));
    assert!(t.config_json.contains("\"win_points\":1"));
}

#[test]
fn create_extra_config_must_not_override_team_size() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create_tournament_impl(&c, CreateTournamentInput {
        preset_id: "duel".into(), name: "X".into(), mode: None, target_wins: None,
        team_size: Some(1), scoring: None,
        extra_config: Some(serde_json::json!({ "team_size": 99 })),
    }).unwrap();
    assert!(t.config_json.contains("\"team_size\":1"));
}

#[test]
fn create_gives_each_tournament_a_different_seed() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let seeds: HashSet<u64> = (0..20).map(|_| create(&c, "draw_once", Some(2), None).seed).collect();
    assert_eq!(seeds.len(), 20);
}

#[test]
fn create_writes_an_audit_entry() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "duel", None, None);
    let log = list_audit_log_impl(&c, None).unwrap();
    assert!(log.iter().any(|e| e.action == "create_tournament" && e.entity_id == Some(t.id)));
}

// ════════════════════════════════════════════════════════════════════════════
//  05 - LEITURAS
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn read_missing_tournament_is_not_found() {
    let d = db();
    let c = d.conn.lock().unwrap();
    expect_not_found(get_tournament_impl(&c, 9999));
    expect_not_found(list_teams_impl(&c, 9999));
    expect_not_found(plan_tournament_update_impl(&c, 9999, &empty_patch()));
    expect_not_found(export_tournament_csv_impl(&c, 9999));
    expect_not_found(export_tournament_json_impl(&c, 9999));
}

#[test]
fn read_empty_collections_are_empty_not_errors() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "duel", None, None);
    assert!(list_matches_impl(&c, t.id).unwrap().is_empty());
    assert!(load_players(&c, t.id).unwrap().is_empty());
    assert!(list_teams_impl(&c, t.id).unwrap().is_empty());
    assert!(list_matches_impl(&c, 9999).unwrap().is_empty());
}

#[test]
fn read_tournament_list_is_newest_first() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let old = mk_at(&c, "league", "registration", 1, &Scoring::free(), 100);
    let new = mk_at(&c, "league", "registration", 1, &Scoring::free(), 200);
    let list = list_tournaments_impl(&c).unwrap();
    assert_eq!(list[0].id, new);
    assert_eq!(list[1].id, old);
}

#[test]
fn read_tournament_list_is_capped() {
    let d = db();
    let c = d.conn.lock().unwrap();
    for i in 0..205 {
        mk_at(&c, "league", "registration", 1, &Scoring::free(), i);
    }
    assert_eq!(list_tournaments_impl(&c).unwrap().len(), 200);
}

#[test]
fn read_matches_are_ordered_by_round_then_bracket_position() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = mk(&c, "knockout", "running", 1, &Scoring::free());
    let a = team(&c, t, &[person(&c, t, "A")]);
    let b = team(&c, t, &[person(&c, t, "B")]);
    let late = bracket_game(&c, t, 2, 0, a, Some(b), "draft");
    let second = bracket_game(&c, t, 1, 1, a, Some(b), "draft");
    let first = bracket_game(&c, t, 1, 0, a, Some(b), "draft");
    let ids: Vec<i64> = list_matches_impl(&c, t).unwrap().iter().map(|m| m.id).collect();
    assert_eq!(ids, vec![first, second, late]);
}

// ════════════════════════════════════════════════════════════════════════════
//  06 - INSCRIÇÕES: PESSOAS
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn roster_add_people_one_by_one() {
    // Simula o formulário "Nova pessoa" com Enter repetido.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "rotating", Some(2), None);
    for n in ["Ana", "Bruno", "Carla"] {
        add_player_impl(&c, t.id, n.into()).unwrap();
    }
    let ps = load_players(&c, t.id).unwrap();
    assert_eq!(ps.len(), 3);
    assert!(ps.iter().all(|p| p.wins == 0 && p.draws == 0 && p.losses == 0));
}

#[test]
fn roster_person_name_is_trimmed_and_validated() {
    // Simula escrever nomes com espaços a mais e um nome com quebra de linha.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "rotating", Some(2), None);
    assert_eq!(add_player_impl(&c, t.id, "  Zé  ".into()).unwrap().name, "Zé");
    expect_validation(add_player_impl(&c, t.id, "".into()), "vazio");
    expect_validation(add_player_impl(&c, t.id, "x".repeat(101)), "excede 100");
    //Whitespace nas pontas é limpo; no meio é inválido.
    expect_validation(add_player_impl(&c, t.id, "Zé\nManel".into()), "caracteres inválidos");
}

#[test]
fn roster_duplicate_people_are_allowed_across_the_list() {
    // Dois "João" na mesma noite é normal - só dentro da mesma equipa é erro.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "rotating", Some(2), None);
    add_player_impl(&c, t.id, "João".into()).unwrap();
    add_player_impl(&c, t.id, "João".into()).unwrap();
    assert_eq!(load_players(&c, t.id).unwrap().len(), 2);
}

#[test]
fn roster_people_blocked_in_team_formats_while_running() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = mk(&c, "fixed_pairs", "running", 2, &Scoring::sueca());
    expect_validation(add_player_impl(&c, t, "Zé".into()), "usa equipas");
    let k = mk(&c, "knockout", "running", 1, &Scoring::free());
    expect_validation(add_player_impl(&c, k, "Zé".into()), "usa equipas");
}

#[test]
fn roster_people_allowed_in_draw_formats_while_running() {
    // Numa rotação podes juntar gente entre rondas.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = mk(&c, "rotating", "running", 2, &Scoring::sueca());
    assert!(add_player_impl(&c, t, "Zé".into()).is_ok());
}

#[test]
fn roster_people_blocked_after_the_tournament_ends() {
    let d = db();
    let c = d.conn.lock().unwrap();
    for st in ["finished", "aborted"] {
        let t = mk(&c, "rotating", st, 2, &Scoring::sueca());
        expect_validation(add_player_impl(&c, t, "Zé".into()), "já terminou");
    }
}

#[test]
fn roster_add_person_to_missing_tournament() {
    let d = db();
    let c = d.conn.lock().unwrap();
    expect_not_found(add_player_impl(&c, 9999, "Zé".into()));
}

#[test]
fn roster_remove_person_deletes_the_row() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "rotating", Some(2), None);
    let p = add_player_impl(&c, t.id, "Zé".into()).unwrap();
    remove_player_impl(&c, p.id).unwrap();
    assert!(load_players(&c, t.id).unwrap().is_empty());
}

#[test]
fn roster_remove_missing_person() {
    let d = db();
    let c = d.conn.lock().unwrap();
    expect_not_found(remove_player_impl(&c, 9999));
}

// ════════════════════════════════════════════════════════════════════════════
//  07 - INSCRIÇÕES: EQUIPAS
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn teams_register_every_size_from_one_to_eleven() {
    // Simula inscrever equipas de 1v1 até 11v11 pelo formulário da Gestão.
    let d = db();
    let c = d.conn.lock().unwrap();
    for size in 1..=11 {
        let t = create(&c, "knockout", Some(size), None);
        let tw = api_team(&c, t.id, size as usize, "E");
        assert_eq!(tw.members.len(), size as usize);
        assert_eq!(members_of(&c, tw.team.id).len(), size as usize);
        assert_eq!(tw.team.player_a_id, tw.members[0].player_id);
        assert_eq!(tw.team.player_b_id, tw.members.get(1).map(|m| m.player_id));
    }
}

#[test]
fn teams_slots_are_numbered_in_order() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "knockout", Some(5), None);
    let tw = api_team(&c, t.id, 5, "E");
    for (i, m) in tw.members.iter().enumerate() {
        assert_eq!(m.slot, (i + 1) as u32);
        assert_eq!(m.name, format!("E{}", i + 1));
    }
}

#[test]
fn teams_wrong_member_count_is_rejected() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "knockout", Some(5), None);
    expect_validation(add_team_impl(&c, t.id, vec!["A".into(), "B".into()], None), "exatamente 5");
    expect_validation(add_team_impl(&c, t.id, vec![], None), "exatamente 5");
    let many: Vec<String> = (0..6).map(|i| format!("P{}", i)).collect();
    expect_validation(add_team_impl(&c, t.id, many, None), "exatamente 5");
}

#[test]
fn teams_optional_label_is_stored() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "knockout", Some(2), None);
    let tw = add_team_impl(&c, t.id, vec!["Rui".into(), "Zé".into()], Some("Os Finos FC".into())).unwrap();
    assert_eq!(tw.team.name.as_deref(), Some("Os Finos FC"));
}

#[test]
fn teams_blank_label_becomes_none() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "knockout", Some(1), None);
    for blank in ["", "   "] {
        let tw = add_team_impl(&c, t.id, vec![format!("P{}", blank.len())], Some(blank.into())).unwrap();
        assert!(tw.team.name.is_none());
    }
}

#[test]
fn teams_overlong_label_is_rejected() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "knockout", Some(1), None);
    expect_validation(
        add_team_impl(&c, t.id, vec!["A".into()], Some("x".repeat(101))),
        "excede 100");
}

#[test]
fn teams_duplicate_names_inside_a_team_are_rejected() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "knockout", Some(3), None);
    expect_validation(
        add_team_impl(&c, t.id, vec!["Zé".into(), "Zé".into(), "Ana".into()], None),
        "repetidos");
    // A comparação ignora maiúsculas, não acentos: "ZÉ" e "zé" são a mesma pessoa.
    expect_validation(
        add_team_impl(&c, t.id, vec!["ZÉ".into(), "zé".into(), "Ana".into()], None),
        "repetidos");
}

#[test]
fn teams_empty_member_name_is_rejected_with_its_position() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "knockout", Some(3), None);
    expect_validation(
        add_team_impl(&c, t.id, vec!["A".into(), "".into(), "C".into()], None),
        "Pessoa 2");
}

#[test]
fn teams_same_name_in_different_teams_is_fine() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "knockout", Some(1), None);
    add_team_impl(&c, t.id, vec!["Zé".into()], None).unwrap();
    add_team_impl(&c, t.id, vec!["Zé".into()], None).unwrap();
    assert_eq!(list_teams_impl(&c, t.id).unwrap().len(), 2);
}

#[test]
fn teams_registering_a_team_creates_its_people() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "knockout", Some(4), None);
    api_team(&c, t.id, 4, "E");
    assert_eq!(load_players(&c, t.id).unwrap().len(), 4);
}

#[test]
fn teams_draw_formats_refuse_manual_teams() {
    // "Sorteio Único" e "Rotação" inscrevem pessoas, não equipas.
    let d = db();
    let c = d.conn.lock().unwrap();
    for preset in ["draw_once", "rotating"] {
        let t = create(&c, preset, Some(2), None);
        expect_validation(
            add_team_impl(&c, t.id, vec!["A".into(), "B".into()], None),
            "sorteia as equipas");
    }
}

#[test]
fn teams_closed_formats_lock_the_roster_once_running() {
    let d = db();
    let c = d.conn.lock().unwrap();
    for mode in ["knockout", "league"] {
        let t = mk(&c, mode, "running", 1, &Scoring::free());
        expect_validation(add_team_impl(&c, t, vec!["A".into()], None), "quadro fechado");
    }
}

#[test]
fn teams_open_formats_accept_teams_mid_tournament() {
    // Equipas Fixas: chega mais uma dupla, entra na próxima ronda.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "fixed_teams", Some(2), None);
    api_team(&c, t.id, 2, "A");
    api_team(&c, t.id, 2, "B");
    start_tournament_impl(&c, t.id).unwrap();
    assert!(add_team_impl(&c, t.id, vec!["Z1".into(), "Z2".into()], Some("C".into())).is_ok());
}

#[test]
fn teams_registration_reopens_after_a_restart() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "knockout", Some(1), None);
    api_team(&c, t.id, 1, "A");
    api_team(&c, t.id, 1, "B");
    start_tournament_impl(&c, t.id).unwrap();
    restart_tournament_impl(&c, t.id, false).unwrap();
    assert!(add_team_impl(&c, t.id, vec!["C".into()], None).is_ok());
}

#[test]
fn teams_finished_tournament_refuses_new_teams() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = mk(&c, "league", "finished", 1, &Scoring::free());
    expect_validation(add_team_impl(&c, t, vec!["A".into()], None), "já terminou");
}

#[test]
fn teams_pair_wrapper_still_works() {
    // API antiga (duplas de sueca) continua a funcionar.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "fixed_teams", Some(2), None);
    let tw = add_team_pair_impl(&c, t.id, "Ana".into(), "Bruno".into()).unwrap();
    assert_eq!(tw.members.len(), 2);
    assert_eq!(tw.members[0].name, "Ana");
}

#[test]
fn teams_list_is_ordered_by_wins_in_open_formats() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = mk(&c, "fixed_pairs", "running", 1, &Scoring::free());
    let a = team(&c, t, &[person(&c, t, "A")]);
    let b = team(&c, t, &[person(&c, t, "B")]);
    c.execute("UPDATE teams SET wins=1 WHERE id=?1", params![a]).unwrap();
    let list = list_teams_impl(&c, t).unwrap();
    assert_eq!(list[0].team.id, a);
    assert_eq!(list[1].team.id, b);
}

#[test]
fn teams_list_is_ordered_by_points_in_a_league() {
    // 1V+2E = 5 pontos ganha a 1V+0E = 3 pontos, mesmo com menos vitórias… não:
    // aqui o segundo tem 1V e o primeiro 1V+2E → primeiro à frente.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = mk(&c, "league", "running", 1, &Scoring::free());
    let a = team(&c, t, &[person(&c, t, "A")]);
    let b = team(&c, t, &[person(&c, t, "B")]);
    c.execute("UPDATE teams SET wins=1, draws=2 WHERE id=?1", params![a]).unwrap();
    c.execute("UPDATE teams SET wins=1 WHERE id=?1", params![b]).unwrap();
    let list = list_teams_impl(&c, t).unwrap();
    assert_eq!(list[0].team.id, a);
}

#[test]
fn teams_list_uses_the_custom_points_table() {
    // Tabela 1/0/0 com vitória por pontos: ordena por essa tabela, não por 3/1.
    let d = db();
    let c = d.conn.lock().unwrap();
    let s = Scoring { win_points: 1, draw_points: 0, loss_points: 0, victory: Victory::Points, ..Scoring::free() };
    let t = mk(&c, "fixed_pairs", "running", 1, &s);
    let a = team(&c, t, &[person(&c, t, "A")]);
    let b = team(&c, t, &[person(&c, t, "B")]);
    c.execute("UPDATE teams SET wins=2 WHERE id=?1", params![a]).unwrap();
    c.execute("UPDATE teams SET wins=1, draws=5 WHERE id=?1", params![b]).unwrap();
    let list = list_teams_impl(&c, t).unwrap();
    assert_eq!(list[0].team.id, a);
}

#[test]
fn teams_ties_are_broken_by_goal_difference_then_scored() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = mk(&c, "league", "running", 1, &Scoring::free());
    let a = team(&c, t, &[person(&c, t, "A")]);
    let b = team(&c, t, &[person(&c, t, "B")]);
    c.execute("UPDATE teams SET wins=1, points_for=5, points_against=1 WHERE id=?1", params![a]).unwrap();
    c.execute("UPDATE teams SET wins=1, points_for=9, points_against=2 WHERE id=?1", params![b]).unwrap();
    assert_eq!(list_teams_impl(&c, t).unwrap()[0].team.id, b);
}

// ════════════════════════════════════════════════════════════════════════════
//  08 - EDITAR EQUIPAS
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn teams_rename_at_any_time_even_mid_game() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "knockout", Some(1), None);
    let a = api_team(&c, t.id, 1, "A");
    api_team(&c, t.id, 1, "B");
    let ms = start_tournament_impl(&c, t.id).unwrap();
    live(&c, ms[0].id, 1);
    let renamed = update_team_impl(&c, a.team.id, Some("Os Finos".into()), None).unwrap();
    assert_eq!(renamed.team.name.as_deref(), Some("Os Finos"));
}

#[test]
fn teams_rename_to_blank_clears_the_label() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "knockout", Some(1), None);
    let a = api_team(&c, t.id, 1, "A");
    let cleared = update_team_impl(&c, a.team.id, Some("  ".into()), None).unwrap();
    assert!(cleared.team.name.is_none());
}

#[test]
fn teams_members_can_be_swapped_before_any_game() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "knockout", Some(2), None);
    let a = api_team(&c, t.id, 2, "A");
    let updated = update_team_impl(&c, a.team.id, None, Some(vec!["Novo1".into(), "Novo2".into()])).unwrap();
    assert_eq!(updated.members[0].name, "Novo1");
    assert_eq!(updated.members[1].name, "Novo2");
}

#[test]
fn teams_swapping_members_cleans_up_orphan_people() {
    // Simula trocar as duas pessoas de uma equipa antes de haver jogos.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "knockout", Some(2), None);
    let a = api_team(&c, t.id, 2, "A");
    let updated = update_team_impl(&c, a.team.id, None, Some(vec!["Novo1".into(), "Novo2".into()])).unwrap();
    // O SQLite reutiliza rowids depois de apagar - compara-se por nome, não por id.
    let names: Vec<String> = load_players(&c, t.id).unwrap().into_iter().map(|p| p.name).collect();
    assert_eq!(names, vec!["Novo1".to_string(), "Novo2".to_string()]);
    assert_eq!(player_row(&c, updated.members[0].player_id).name, "Novo1");
    // As colunas de compatibilidade acompanham o novo plantel.
    assert_eq!(team_row(&c, a.team.id).player_a_id, updated.members[0].player_id);
}

#[test]
fn teams_members_lock_after_the_first_game() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "knockout", Some(1), None);
    let a = api_team(&c, t.id, 1, "A");
    api_team(&c, t.id, 1, "B");
    start_tournament_impl(&c, t.id).unwrap();
    expect_validation(
        update_team_impl(&c, a.team.id, None, Some(vec!["Outro".into()])),
        "já tem jogos");
}

#[test]
fn teams_member_swap_must_respect_the_tournament_size() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "knockout", Some(3), None);
    let a = api_team(&c, t.id, 3, "A");
    expect_validation(
        update_team_impl(&c, a.team.id, None, Some(vec!["Só".into()])),
        "exatamente 3");
}

#[test]
fn teams_member_swap_rejects_duplicates() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "knockout", Some(2), None);
    let a = api_team(&c, t.id, 2, "A");
    expect_validation(
        update_team_impl(&c, a.team.id, None, Some(vec!["Zé".into(), "Zé".into()])),
        "repetidos");
}

#[test]
fn teams_update_missing_team() {
    let d = db();
    let c = d.conn.lock().unwrap();
    expect_not_found(update_team_impl(&c, 9999, Some("X".into()), None));
}

#[test]
fn teams_update_with_nothing_only_audits() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "knockout", Some(1), None);
    let a = api_team(&c, t.id, 1, "A");
    let same = update_team_impl(&c, a.team.id, None, None).unwrap();
    assert_eq!(same.team.id, a.team.id);
    assert!(list_audit_log_impl(&c, None).unwrap().iter().any(|e| e.action == "update_team"));
}

// ════════════════════════════════════════════════════════════════════════════
//  09 - REMOÇÕES E CASCATAS
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn remove_team_deletes_its_matches_and_members() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = mk(&c, "fixed_pairs", "registration", 2, &Scoring::sueca());
    let a = team(&c, t, &[person(&c, t, "A1"), person(&c, t, "A2")]);
    let b = team(&c, t, &[person(&c, t, "B1"), person(&c, t, "B2")]);
    game(&c, t, 1, a, Some(b), "draft");
    remove_team_impl(&c, a).unwrap();
    assert_eq!(count(&c, &format!("SELECT COUNT(*) FROM matches WHERE tournament_id={}", t)), 0);
    assert_eq!(count(&c, &format!("SELECT COUNT(*) FROM team_members WHERE team_id={}", a)), 0);
    assert_eq!(count(&c, &format!("SELECT COUNT(*) FROM teams WHERE id={}", a)), 0);
}

#[test]
fn remove_team_is_blocked_while_its_match_is_live() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = mk(&c, "fixed_pairs", "running", 1, &Scoring::free());
    let a = team(&c, t, &[person(&c, t, "A")]);
    let b = team(&c, t, &[person(&c, t, "B")]);
    let m = game(&c, t, 1, a, Some(b), "draft");
    live(&c, m, 1);
    expect_validation(remove_team_impl(&c, a), "a jogar");
}

#[test]
fn remove_team_is_allowed_after_the_result_is_in() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = mk(&c, "fixed_pairs", "running", 1, &Scoring::free());
    let a = team(&c, t, &[person(&c, t, "A")]);
    let b = team(&c, t, &[person(&c, t, "B")]);
    let m = game(&c, t, 1, a, Some(b), "draft");
    play(&c, m, 1, 3, 1);
    assert!(remove_team_impl(&c, a).is_ok());
}

#[test]
fn remove_missing_team() {
    let d = db();
    let c = d.conn.lock().unwrap();
    expect_not_found(remove_team_impl(&c, 9999));
}

#[test]
fn remove_person_cascades_through_the_team() {
    // Tirar uma pessoa de uma dupla dissolve a dupla - não fica meia equipa.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = mk(&c, "fixed_pairs", "registration", 2, &Scoring::sueca());
    let p = person(&c, t, "A");
    let q = person(&c, t, "B");
    let a = team(&c, t, &[p, q]);
    remove_player_impl(&c, p).unwrap();
    assert_eq!(count(&c, &format!("SELECT COUNT(*) FROM teams WHERE id={}", a)), 0);
    assert_eq!(count(&c, &format!("SELECT COUNT(*) FROM team_members WHERE team_id={}", a)), 0);
    assert_eq!(count(&c, &format!("SELECT COUNT(*) FROM players WHERE id={}", p)), 0);
    assert_eq!(count(&c, &format!("SELECT COUNT(*) FROM players WHERE id={}", q)), 1);
}

#[test]
fn remove_person_cascades_through_matches() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = mk(&c, "fixed_pairs", "registration", 1, &Scoring::free());
    let p = person(&c, t, "A");
    let a = team(&c, t, &[p]);
    let b = team(&c, t, &[person(&c, t, "B")]);
    game(&c, t, 1, a, Some(b), "draft");
    remove_player_impl(&c, p).unwrap();
    assert_eq!(count(&c, &format!("SELECT COUNT(*) FROM matches WHERE tournament_id={}", t)), 0);
}

#[test]
fn remove_person_is_blocked_while_playing() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = mk(&c, "fixed_pairs", "running", 1, &Scoring::free());
    let p = person(&c, t, "A");
    let a = team(&c, t, &[p]);
    let b = team(&c, t, &[person(&c, t, "B")]);
    let m = game(&c, t, 1, a, Some(b), "draft");
    live(&c, m, 1);
    expect_validation(remove_player_impl(&c, p), "a jogar");
}

#[test]
fn remove_person_in_eleven_a_side_dissolves_the_whole_team() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "knockout", Some(11), None);
    let tw = api_team(&c, t.id, 11, "E");
    remove_player_impl(&c, tw.members[5].player_id).unwrap();
    assert_eq!(count(&c, &format!("SELECT COUNT(*) FROM teams WHERE id={}", tw.team.id)), 0);
    assert_eq!(load_players(&c, t.id).unwrap().len(), 10);
}

#[test]
fn remove_loose_person_leaves_teams_alone() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "knockout", Some(1), None);
    api_team(&c, t.id, 1, "E");
    let loose = add_player_impl(&c, t.id, "Avulso".into()).unwrap();
    remove_player_impl(&c, loose.id).unwrap();
    assert_eq!(list_teams_impl(&c, t.id).unwrap().len(), 1);
}

// ════════════════════════════════════════════════════════════════════════════
//  10 - ARRANCAR O TORNEIO
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn start_fixed_teams_needs_two_teams() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "fixed_teams", Some(2), None);
    expect_validation(start_tournament_impl(&c, t.id), "pelo menos 2 equipas");
    api_team(&c, t.id, 2, "A");
    expect_validation(start_tournament_impl(&c, t.id), "pelo menos 2 equipas");
    api_team(&c, t.id, 2, "B");
    assert!(start_tournament_impl(&c, t.id).is_ok());
}

#[test]
fn start_fixed_teams_pairs_them_and_leaves_tables_unassigned() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "fixed_teams", Some(2), None);
    api_team(&c, t.id, 2, "A");
    api_team(&c, t.id, 2, "B");
    let ms = start_tournament_impl(&c, t.id).unwrap();
    assert_eq!(ms.len(), 1);
    assert_eq!(ms[0].table_no, 0);
    assert_eq!(ms[0].status, "draft");
    assert_eq!(ms[0].round, 1);
    assert_eq!(tourn_status(&c, t.id), "running");
}

#[test]
fn start_odd_team_count_gives_a_bye_with_a_win() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "fixed_teams", Some(1), None);
    let a = api_team(&c, t.id, 1, "A");
    api_team(&c, t.id, 1, "B");
    api_team(&c, t.id, 1, "C");
    let ms = start_tournament_impl(&c, t.id).unwrap();
    let byes: Vec<&Match> = ms.iter().filter(|m| m.result_type.as_deref() == Some("bye")).collect();
    assert_eq!(byes.len(), 1);
    assert_eq!(byes[0].status, "finished");
    assert_eq!(count(&c, "SELECT SUM(wins) FROM teams"), 1);
    assert!(a.team.id > 0);
}

#[test]
fn start_draw_once_needs_a_multiple_of_the_team_size() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "draw_once", Some(3), None);
    people(&c, t.id, 7);
    expect_validation(start_tournament_impl(&c, t.id), "múltiplo de 3");
}

#[test]
fn start_draw_once_needs_at_least_two_teams_worth() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "draw_once", Some(2), None);
    people(&c, t.id, 2);
    expect_validation(start_tournament_impl(&c, t.id), "mínimo 4");
}

#[test]
fn start_draw_once_forms_fixed_teams_from_people() {
    // 12 pessoas, equipas de 3 → 4 equipas, 2 jogos.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "draw_once", Some(3), None);
    people(&c, t.id, 12);
    let ms = start_tournament_impl(&c, t.id).unwrap();
    assert_eq!(ms.len(), 2);
    assert_eq!(count(&c, "SELECT COUNT(*) FROM teams"), 4);
    assert_eq!(count(&c, "SELECT COUNT(*) FROM team_members"), 12);
}

#[test]
fn start_draw_once_is_reproducible_with_the_same_seed() {
    let make = || {
        let d = db();
        let ids = {
            let c = d.conn.lock().unwrap();
            let t = mk(&c, "random_once", "registration", 2, &Scoring::sueca());
            people(&c, t, 8);
            start_tournament_impl(&c, t).unwrap();
            let mut s = c.prepare("SELECT player_a_id, player_b_id FROM teams ORDER BY id").unwrap();
            let rows = s.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))).unwrap();
            rows.collect::<Result<Vec<_>, _>>().unwrap()
        };
        ids
    };
    assert_eq!(make(), make());
}

#[test]
fn start_rotating_records_the_first_partnerships() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "rotating", Some(2), None);
    people(&c, t.id, 8);
    start_tournament_impl(&c, t.id).unwrap();
    assert_eq!(count(&c, "SELECT COUNT(*) FROM partnerships"), 4);
    assert_eq!(count(&c, "SELECT COUNT(*) FROM teams"), 4);
}

#[test]
fn start_rotating_with_fives_does_not_record_pair_partnerships() {
    // A tabela de parcerias só faz sentido para duplas.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "rotating", Some(5), None);
    people(&c, t.id, 20);
    let ms = start_tournament_impl(&c, t.id).unwrap();
    assert_eq!(ms.len(), 2);
    assert_eq!(count(&c, "SELECT COUNT(*) FROM partnerships"), 0);
}

#[test]
fn start_knockout_builds_the_whole_bracket_up_front() {
    // 4 equipas → 2 meias + 1 final placeholder = 3 jogos.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "duel", None, None);
    for l in ["A", "B", "C", "D"] { api_team(&c, t.id, 1, l); }
    let ms = start_tournament_impl(&c, t.id).unwrap();
    assert_eq!(ms.len(), 3);
    let final_m = ms.iter().find(|m| m.round == 2).unwrap();
    assert_eq!(final_m.team_a_id, 0);
    assert!(final_m.team_b_id.is_none());
    assert_eq!(final_m.table_no, 0);
    assert_eq!(final_m.bracket_position, Some(0));
}

#[test]
fn start_knockout_resolves_byes_immediately() {
    // 3 equipas: a primeira passa à final sem jogar.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "duel", None, None);
    for l in ["A", "B", "C"] { api_team(&c, t.id, 1, l); }
    let ms = start_tournament_impl(&c, t.id).unwrap();
    assert_eq!(ms.iter().filter(|m| m.result_type.as_deref() == Some("bye")).count(), 1);
    let final_m = ms.iter().find(|m| m.round == 2).unwrap();
    assert!(final_m.team_a_id > 0);
    assert!(final_m.team_b_id.is_none());
}

#[test]
fn start_knockout_shape_for_every_team_count() {
    // total de jogos = equipas - 1 + byes; placeholders sempre presentes.
    for n in 2usize..=9 {
        let d = db();
        let c = d.conn.lock().unwrap();
        let t = create(&c, "duel", None, None);
        for i in 0..n { api_team(&c, t.id, 1, &format!("E{}", i)); }
        let ms = start_tournament_impl(&c, t.id).unwrap();
        let byes = n.next_power_of_two() - n;
        assert_eq!(ms.len(), n - 1 + byes, "n={}", n);
        assert_eq!(ms.iter().filter(|m| m.result_type.as_deref() == Some("bye")).count(), byes);
    }
}

#[test]
fn start_knockout_accepts_loose_people_and_groups_them() {
    // 22 pessoas avulsas, 11v11 → 2 equipas → 1 final.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "knockout", Some(11), None);
    people(&c, t.id, 22);
    let ms = start_tournament_impl(&c, t.id).unwrap();
    assert_eq!(ms.len(), 1);
    assert_eq!(count(&c, "SELECT COUNT(*) FROM teams"), 2);
    assert_eq!(count(&c, "SELECT COUNT(*) FROM team_members"), 22);
}

#[test]
fn start_knockout_prefers_registered_teams_over_loose_people() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "knockout", Some(2), None);
    api_team(&c, t.id, 2, "A");
    api_team(&c, t.id, 2, "B");
    let ms = start_tournament_impl(&c, t.id).unwrap();
    assert_eq!(ms.len(), 1);
    assert_eq!(count(&c, "SELECT COUNT(*) FROM teams"), 2);
}

#[test]
fn start_knockout_rejects_a_bad_number_of_loose_people() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "knockout", Some(5), None);
    people(&c, t.id, 13);
    expect_validation(start_tournament_impl(&c, t.id), "múltiplo de 5");
}

#[test]
fn start_league_generates_the_full_calendar() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "league", Some(1), None);
    for l in ["A", "B", "C", "D"] { api_team(&c, t.id, 1, l); }
    let ms = start_tournament_impl(&c, t.id).unwrap();
    assert_eq!(ms.len(), 6);
    let rounds: HashSet<u32> = ms.iter().map(|m| m.round).collect();
    assert_eq!(rounds.len(), 3);
    assert!(ms.iter().all(|m| m.table_no == 0));
}

#[test]
fn start_league_with_odd_teams_gives_byes() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "league", Some(1), None);
    for l in ["A", "B", "C"] { api_team(&c, t.id, 1, l); }
    let ms = start_tournament_impl(&c, t.id).unwrap();
    assert_eq!(ms.iter().filter(|m| m.result_type.as_deref() == Some("bye")).count(), 3);
    assert_eq!(ms.iter().filter(|m| m.result_type.is_none()).count(), 3);
}

#[test]
fn start_twice_is_rejected() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "duel", None, None);
    api_team(&c, t.id, 1, "A");
    api_team(&c, t.id, 1, "B");
    start_tournament_impl(&c, t.id).unwrap();
    expect_validation(start_tournament_impl(&c, t.id), "já arrancou");
}

#[test]
fn start_missing_tournament() {
    let d = db();
    let c = d.conn.lock().unwrap();
    expect_not_found(start_tournament_impl(&c, 9999));
}

#[test]
fn start_writes_an_audit_entry() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "duel", None, None);
    api_team(&c, t.id, 1, "A");
    api_team(&c, t.id, 1, "B");
    start_tournament_impl(&c, t.id).unwrap();
    assert!(list_audit_log_impl(&c, None).unwrap().iter().any(|e| e.action == "start_tournament"));
}

// ════════════════════════════════════════════════════════════════════════════
//  11 - CICLO DE VIDA DA MESA
// ════════════════════════════════════════════════════════════════════════════

fn two_team_tournament(c: &Connection) -> (i64, i64, i64, i64) {
    let t = mk(c, "fixed_pairs", "running", 1, &Scoring::free());
    let a = team(c, t, &[person(c, t, "A")]);
    let b = team(c, t, &[person(c, t, "B")]);
    let m = game(c, t, 1, a, Some(b), "draft");
    (t, a, b, m)
}

#[test]
fn table_assign_rejects_zero_and_negative() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let (_, _, _, m) = two_team_tournament(&c);
    expect_validation(assign_table_impl(&c, m, 0), "inválido");
    expect_validation(assign_table_impl(&c, m, -3), "inválido");
}

#[test]
fn table_assign_moves_draft_to_pending_and_stamps_time() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let (_, _, _, m) = two_team_tournament(&c);
    assign_table_impl(&c, m, 7).unwrap();
    let row = match_row(&c, m);
    assert_eq!(row.table_no, 7);
    assert_eq!(row.status, "pending");
    assert!(row.assigned_at.is_some());
    assert!(row.started_at.is_none());
}

#[test]
fn table_assign_twice_is_rejected() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let (_, _, _, m) = two_team_tournament(&c);
    assign_table_impl(&c, m, 1).unwrap();
    expect_validation(assign_table_impl(&c, m, 2), "sem mesa");
}

#[test]
fn table_assign_is_refused_on_a_bracket_placeholder() {
    // Ainda não se sabe quem joga - não há mesa para dar.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = mk(&c, "knockout", "running", 1, &Scoring::free());
    let m = bracket_game(&c, t, 2, 0, 0, None, "draft");
    expect_validation(assign_table_impl(&c, m, 3), "apuramento");
}

#[test]
fn table_assign_is_refused_when_only_one_side_is_known() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = mk(&c, "knockout", "running", 1, &Scoring::free());
    let a = team(&c, t, &[person(&c, t, "A")]);
    let m = bracket_game(&c, t, 2, 0, a, None, "draft");
    expect_validation(assign_table_impl(&c, m, 3), "apuramento");
}

#[test]
fn table_two_pending_matches_may_share_a_number() {
    // Só uma partida A JOGAR é que ocupa a mesa.
    let d = db();
    let c = d.conn.lock().unwrap();
    let (t, a, b, m1) = two_team_tournament(&c);
    let m2 = game(&c, t, 1, a, Some(b), "draft");
    assign_table_impl(&c, m1, 5).unwrap();
    assert!(assign_table_impl(&c, m2, 5).is_ok());
}

#[test]
fn table_assign_is_refused_when_the_table_is_live() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let (t, a, b, m1) = two_team_tournament(&c);
    let m2 = game(&c, t, 1, a, Some(b), "draft");
    live(&c, m1, 5);
    expect_validation(assign_table_impl(&c, m2, 5), "ocupada");
}

#[test]
fn table_numbers_are_scoped_per_tournament() {
    // Mesa 5 no torneio A não colide com mesa 5 no torneio B.
    let d = db();
    let c = d.conn.lock().unwrap();
    let (_, _, _, m1) = two_team_tournament(&c);
    let (_, _, _, m2) = two_team_tournament(&c);
    live(&c, m1, 5);
    assert!(assign_table_impl(&c, m2, 5).is_ok());
}

#[test]
fn table_assign_missing_match() {
    let d = db();
    let c = d.conn.lock().unwrap();
    expect_not_found(assign_table_impl(&c, 9999, 1));
}

#[test]
fn table_unassign_returns_to_draft_and_clears_everything() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let (_, _, _, m) = two_team_tournament(&c);
    assign_table_impl(&c, m, 7).unwrap();
    unassign_table_impl(&c, m).unwrap();
    let row = match_row(&c, m);
    assert_eq!(row.table_no, 0);
    assert_eq!(row.status, "draft");
    assert!(row.assigned_at.is_none());
}

#[test]
fn table_unassign_is_refused_once_playing() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let (_, _, _, m) = two_team_tournament(&c);
    live(&c, m, 7);
    expect_validation(unassign_table_impl(&c, m), "não começados");
}

#[test]
fn table_unassign_is_refused_on_a_draft() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let (_, _, _, m) = two_team_tournament(&c);
    expect_validation(unassign_table_impl(&c, m), "não começados");
}

#[test]
fn table_unassign_is_refused_after_the_result() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let (_, _, _, m) = two_team_tournament(&c);
    play(&c, m, 7, 2, 1);
    expect_validation(unassign_table_impl(&c, m), "não começados");
}

#[test]
fn table_reassign_to_a_different_number_after_unassign() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let (_, _, _, m) = two_team_tournament(&c);
    assign_table_impl(&c, m, 1).unwrap();
    unassign_table_impl(&c, m).unwrap();
    assign_table_impl(&c, m, 9).unwrap();
    assert_eq!(match_row(&c, m).table_no, 9);
}

#[test]
fn table_start_requires_a_table() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let (_, _, _, m) = two_team_tournament(&c);
    expect_validation(start_match_impl(&c, m), "mesa atribuída");
}

#[test]
fn table_start_stamps_the_clock() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let (_, _, _, m) = two_team_tournament(&c);
    assign_table_impl(&c, m, 3).unwrap();
    start_match_impl(&c, m).unwrap();
    let row = match_row(&c, m);
    assert_eq!(row.status, "playing");
    assert!(row.started_at.is_some());
    assert!(row.finished_at.is_none());
}

#[test]
fn table_start_twice_is_rejected() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let (_, _, _, m) = two_team_tournament(&c);
    live(&c, m, 3);
    expect_validation(start_match_impl(&c, m), "mesa atribuída");
}

#[test]
fn table_start_is_refused_when_the_table_is_busy() {
    // Duas partidas à espera podem partilhar o número; só uma arranca.
    let d = db();
    let c = d.conn.lock().unwrap();
    let (t, a, b, m1) = two_team_tournament(&c);
    let m2 = game(&c, t, 1, a, Some(b), "draft");
    assign_table_impl(&c, m1, 5).unwrap();
    assign_table_impl(&c, m2, 5).unwrap();
    start_match_impl(&c, m1).unwrap();
    assert_eq!(match_status(&c, m1), "playing");
    expect_validation(start_match_impl(&c, m2), "já tem uma partida");
}

#[test]
fn table_frees_up_when_the_match_finishes() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let (t, a, b, m1) = two_team_tournament(&c);
    let m2 = game(&c, t, 1, a, Some(b), "draft");
    play(&c, m1, 5, 2, 0);
    live(&c, m2, 5);
    assert_eq!(match_row(&c, m2).status, "playing");
}

#[test]
fn table_full_lifecycle_writes_three_audit_entries() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let (_, _, _, m) = two_team_tournament(&c);
    assign_table_impl(&c, m, 4).unwrap();
    unassign_table_impl(&c, m).unwrap();
    assign_table_impl(&c, m, 5).unwrap();
    start_match_impl(&c, m).unwrap();
    let log = list_audit_log_impl(&c, None).unwrap();
    for action in ["assign_table", "unassign_table", "start_match"] {
        assert!(log.iter().any(|e| e.action == action && e.entity_id == Some(m)), "{}", action);
    }
}

// ════════════════════════════════════════════════════════════════════════════
//  12 - LANÇAR RESULTADOS
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn result_requires_a_live_match() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let (_, _, _, m) = two_team_tournament(&c);
    expect_validation(
        register_result_impl(&c, RegisterResultInput { match_id: m, result_type: "manual".into(),
            winner: None, score_a: Some(2), score_b: Some(1) }),
        "começa a partida");
    assign_table_impl(&c, m, 1).unwrap();
    expect_validation(
        register_result_impl(&c, RegisterResultInput { match_id: m, result_type: "manual".into(),
            winner: None, score_a: Some(2), score_b: Some(1) }),
        "começa a partida");
}

#[test]
fn result_cannot_be_entered_twice() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let (_, _, _, m) = two_team_tournament(&c);
    play(&c, m, 1, 2, 1);
    expect_validation(
        register_result_impl(&c, RegisterResultInput { match_id: m, result_type: "manual".into(),
            winner: None, score_a: Some(3), score_b: Some(0) }),
        "já tem resultado");
}

#[test]
fn result_requires_both_scores() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let (_, _, _, m) = two_team_tournament(&c);
    live(&c, m, 1);
    expect_validation(
        register_result_impl(&c, RegisterResultInput { match_id: m, result_type: "manual".into(),
            winner: None, score_a: None, score_b: Some(1) }),
        "lado A");
    expect_validation(
        register_result_impl(&c, RegisterResultInput { match_id: m, result_type: "manual".into(),
            winner: None, score_a: Some(1), score_b: None }),
        "lado B");
}

#[test]
fn result_is_refused_on_a_placeholder() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = mk(&c, "knockout", "running", 1, &Scoring::free());
    let m = bracket_game(&c, t, 2, 0, 0, None, "playing");
    expect_validation(
        register_result_impl(&c, RegisterResultInput { match_id: m, result_type: "manual".into(),
            winner: None, score_a: Some(1), score_b: Some(0) }),
        "lado A");
}

#[test]
fn result_ignores_the_legacy_result_type_and_winner_fields() {
    // A API antiga mandava "bandeira"/"capote". Agora o marcador é sempre o lançado.
    let d = db();
    let c = d.conn.lock().unwrap();
    let (_, _, _, m) = two_team_tournament(&c);
    live(&c, m, 1);
    register_result_impl(&c, RegisterResultInput {
        match_id: m, result_type: "bandeira".into(), winner: Some("b".into()),
        score_a: Some(3), score_b: Some(2),
    }).unwrap();
    assert_eq!(scores(&c, m), (3, 2));
    assert_eq!(match_row(&c, m).result_type.as_deref(), Some("manual"));
}

#[test]
fn result_updates_both_teams_symmetrically() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let (_, a, b, m) = two_team_tournament(&c);
    play(&c, m, 1, 5, 2);
    assert_eq!(stats(&c, a), (1, 0, 0, 5, 2));
    assert_eq!(stats(&c, b), (0, 0, 1, 2, 5));
}

#[test]
fn result_marks_the_match_finished_with_a_timestamp() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let (_, _, _, m) = two_team_tournament(&c);
    play(&c, m, 1, 1, 0);
    let row = match_row(&c, m);
    assert_eq!(row.status, "finished");
    assert!(row.finished_at.is_some());
    assert_eq!(row.table_no, 1);
}

#[test]
fn result_free_scoring_accepts_any_margin() {
    let d = db();
    let c = d.conn.lock().unwrap();
    for (a, b) in [(0u32, 1u32), (17, 0), (999, 998)] {
        let (_, _, _, m) = two_team_tournament(&c);
        play(&c, m, 1, a, b);
        assert_eq!(scores(&c, m), (a, b));
    }
}

#[test]
fn result_rejects_scores_above_the_cap() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let (_, _, _, m) = two_team_tournament(&c);
    live(&c, m, 1);
    expect_validation(
        register_result_impl(&c, RegisterResultInput { match_id: m, result_type: "manual".into(),
            winner: None, score_a: Some(1000), score_b: Some(0) }),
        "no máximo");
}

#[test]
fn result_split_enforces_the_pool() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = mk(&c, "fixed_pairs", "running", 2, &Scoring::sueca());
    let a = team(&c, t, &[person(&c, t, "A1"), person(&c, t, "A2")]);
    let b = team(&c, t, &[person(&c, t, "B1"), person(&c, t, "B2")]);
    let m = game(&c, t, 1, a, Some(b), "draft");
    live(&c, m, 1);
    expect_validation(
        register_result_impl(&c, RegisterResultInput { match_id: m, result_type: "manual".into(),
            winner: None, score_a: Some(70), score_b: Some(40) }),
        "somar 120");
    result(&c, m, 70, 50);
    assert_eq!(scores(&c, m), (70, 50));
}

#[test]
fn result_split_accepts_a_custom_pool() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let s = Scoring { mode: ScoreMode::Split, target: 40, ..Scoring::sueca() };
    let t = mk(&c, "fixed_pairs", "running", 1, &s);
    let a = team(&c, t, &[person(&c, t, "A")]);
    let b = team(&c, t, &[person(&c, t, "B")]);
    let m = game(&c, t, 1, a, Some(b), "draft");
    play(&c, m, 1, 25, 15);
    assert_eq!(scores(&c, m), (25, 15));
}

#[test]
fn result_race_enforces_the_target() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = mk(&c, "knockout", "running", 1, &Scoring::race(11));
    let a = team(&c, t, &[person(&c, t, "A")]);
    let b = team(&c, t, &[person(&c, t, "B")]);
    let m = bracket_game(&c, t, 1, 0, a, Some(b), "draft");
    live(&c, m, 1);
    expect_validation(
        register_result_impl(&c, RegisterResultInput { match_id: m, result_type: "manual".into(),
            winner: None, score_a: Some(8), score_b: Some(6) }),
        "chegar a 11");
    result(&c, m, 11, 6);
    assert_eq!(scores(&c, m), (11, 6));
}

#[test]
fn result_per_player_multiplies_by_the_roster() {
    // Cada um marca 2 e 1; plantéis de 3 → 6-3 no marcador da equipa.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = mk(&c, "league", "running", 3, &Scoring::per_player());
    let a = team(&c, t, &[person(&c, t, "A1"), person(&c, t, "A2"), person(&c, t, "A3")]);
    let b = team(&c, t, &[person(&c, t, "B1"), person(&c, t, "B2"), person(&c, t, "B3")]);
    let m = game(&c, t, 1, a, Some(b), "draft");
    play(&c, m, 1, 2, 1);
    assert_eq!(scores(&c, m), (6, 3));
    assert_eq!(stats(&c, a).3, 6);
    assert_eq!(stats(&c, b).3, 3);
}

#[test]
fn result_per_player_handles_uneven_rosters() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = mk(&c, "league", "running", 5, &Scoring::per_player());
    let a = team(&c, t, &[person(&c, t, "A1"), person(&c, t, "A2")]);
    let b = team(&c, t, &[person(&c, t, "B1"), person(&c, t, "B2"), person(&c, t, "B3")]);
    let m = game(&c, t, 1, a, Some(b), "draft");
    play(&c, m, 1, 3, 2);
    assert_eq!(scores(&c, m), (6, 6));
}

#[test]
fn result_draws_are_blocked_when_off() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let (_, _, _, m) = two_team_tournament(&c);
    live(&c, m, 1);
    expect_validation(
        register_result_impl(&c, RegisterResultInput { match_id: m, result_type: "manual".into(),
            winner: None, score_a: Some(2), score_b: Some(2) }),
        "Empates");
}

#[test]
fn result_draws_give_each_side_a_draw() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let s = Scoring { allow_draws: true, ..Scoring::free() };
    let t = mk(&c, "league", "running", 1, &s);
    let a = team(&c, t, &[person(&c, t, "A")]);
    let b = team(&c, t, &[person(&c, t, "B")]);
    let m = game(&c, t, 1, a, Some(b), "draft");
    play(&c, m, 1, 1, 1);
    assert_eq!(stats(&c, a), (0, 1, 0, 1, 1));
    assert_eq!(stats(&c, b), (0, 1, 0, 1, 1));
}

#[test]
fn result_knockout_never_accepts_a_draw_even_if_config_says_yes() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let s = Scoring { allow_draws: true, ..Scoring::free() };
    let t = mk(&c, "knockout", "running", 1, &s);
    let a = team(&c, t, &[person(&c, t, "A")]);
    let b = team(&c, t, &[person(&c, t, "B")]);
    let m = bracket_game(&c, t, 1, 0, a, Some(b), "draft");
    live(&c, m, 1);
    expect_validation(
        register_result_impl(&c, RegisterResultInput { match_id: m, result_type: "manual".into(),
            winner: None, score_a: Some(1), score_b: Some(1) }),
        "Eliminatória");
}

#[test]
fn result_rotating_updates_every_player() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = mk(&c, "rotating", "running", 2, &Scoring::sueca());
    let p1 = person(&c, t, "A1"); let p2 = person(&c, t, "A2");
    let p3 = person(&c, t, "B1"); let p4 = person(&c, t, "B2");
    let a = team(&c, t, &[p1, p2]);
    let b = team(&c, t, &[p3, p4]);
    let m = game(&c, t, 1, a, Some(b), "draft");
    play(&c, m, 1, 80, 40);
    assert_eq!(pstats(&c, p1), (1, 0, 0, 80, 40));
    assert_eq!(pstats(&c, p2), (1, 0, 0, 80, 40));
    assert_eq!(pstats(&c, p3), (0, 0, 1, 40, 80));
    assert_eq!(pstats(&c, p4), (0, 0, 1, 40, 80));
}

#[test]
fn result_rotating_records_player_draws() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let s = Scoring { allow_draws: true, ..Scoring::free() };
    let t = mk(&c, "rotating", "running", 2, &s);
    let p1 = person(&c, t, "A1"); let p2 = person(&c, t, "A2");
    let a = team(&c, t, &[p1, p2]);
    let b = team(&c, t, &[person(&c, t, "B1"), person(&c, t, "B2")]);
    let m = game(&c, t, 1, a, Some(b), "draft");
    play(&c, m, 1, 2, 2);
    assert_eq!(pstats(&c, p1).1, 1);
    assert_eq!(pstats(&c, p2).1, 1);
}

#[test]
fn result_knockout_propagates_the_winner() {
    // Simula lançar as duas meias e ver a final preencher-se sozinha.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create_free(&c, "duel", None);
    for l in ["A", "B", "C", "D"] { api_team(&c, t.id, 1, l); }
    let ms = start_tournament_impl(&c, t.id).unwrap();
    let r1: Vec<&Match> = ms.iter().filter(|m| m.round == 1).collect();
    let final_m = ms.iter().find(|m| m.round == 2).unwrap();
    play(&c, r1[0].id, 1, 3, 0);
    let after = match_row(&c, final_m.id);
    assert!(after.team_a_id > 0);
    assert!(after.team_b_id.is_none());
    play(&c, r1[1].id, 2, 0, 2);
    let after = match_row(&c, final_m.id);
    assert!(after.team_a_id > 0 && after.team_b_id.unwrap_or(0) > 0);
}

#[test]
fn result_closed_formats_finish_the_tournament_when_all_games_are_in() {
    // Simula fechar a última partida de uma eliminatória e de uma liga.
    let d = db();
    let c = d.conn.lock().unwrap();
    for preset in ["duel", "league"] {
        let t = create_free(&c, preset, Some(1));
        api_team(&c, t.id, 1, "A");
        api_team(&c, t.id, 1, "B");
        let ms = start_tournament_impl(&c, t.id).unwrap();
        play(&c, ms[0].id, 1, 2, 1);
        assert_eq!(tourn_status(&c, t.id), "finished", "{}", preset);
        let finished: Option<i64> = c.query_row(
            &format!("SELECT finished_at FROM tournaments WHERE id={}", t.id), [], |r| r.get(0)).unwrap();
        assert!(finished.is_some());
    }
}

#[test]
fn result_open_formats_do_not_auto_finish() {
    // Equipas fixas: o torneio só fecha quando alguém atinge o alvo.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create_free(&c, "fixed_teams", Some(1));
    api_team(&c, t.id, 1, "A");
    api_team(&c, t.id, 1, "B");
    let ms = start_tournament_impl(&c, t.id).unwrap();
    play(&c, ms[0].id, 1, 2, 1);
    assert_eq!(tourn_status(&c, t.id), "running");
}

#[test]
fn result_missing_match() {
    let d = db();
    let c = d.conn.lock().unwrap();
    expect_not_found(register_result_impl(&c, RegisterResultInput {
        match_id: 9999, result_type: "manual".into(), winner: None,
        score_a: Some(1), score_b: Some(0) }));
}

#[test]
fn result_writes_the_score_into_the_audit_trail() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let (_, _, _, m) = two_team_tournament(&c);
    play(&c, m, 1, 4, 2);
    let log = list_audit_log_impl(&c, None).unwrap();
    assert!(log.iter().any(|e| e.action == "register_result" && e.detail.as_deref() == Some("4:2")));
}

// ════════════════════════════════════════════════════════════════════════════
//  13 - REVERTER RESULTADOS
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn revert_undoes_every_statistic() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let (_, a, b, m) = two_team_tournament(&c);
    play(&c, m, 3, 5, 2);
    revert_result_impl(&c, m).unwrap();
    assert_eq!(stats(&c, a), (0, 0, 0, 0, 0));
    assert_eq!(stats(&c, b), (0, 0, 0, 0, 0));
}

#[test]
fn revert_returns_to_pending_and_keeps_the_table() {
    // O operador corrigiu o marcador - a mesa continua atribuída.
    let d = db();
    let c = d.conn.lock().unwrap();
    let (_, _, _, m) = two_team_tournament(&c);
    play(&c, m, 3, 5, 2);
    revert_result_impl(&c, m).unwrap();
    let row = match_row(&c, m);
    assert_eq!(row.status, "pending");
    assert_eq!(row.table_no, 3);
    assert!(row.score_a.is_none() && row.score_b.is_none());
    assert!(row.result_type.is_none());
    assert!(row.finished_at.is_none());
}

#[test]
fn revert_then_replay_with_the_correct_score() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let (_, a, _, m) = two_team_tournament(&c);
    play(&c, m, 1, 5, 2);
    revert_result_impl(&c, m).unwrap();
    start_match_impl(&c, m).unwrap();
    result(&c, m, 2, 5);
    assert_eq!(stats(&c, a), (0, 0, 1, 2, 5));
}

#[test]
fn revert_undoes_draws() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let s = Scoring { allow_draws: true, ..Scoring::free() };
    let t = mk(&c, "league", "running", 1, &s);
    let a = team(&c, t, &[person(&c, t, "A")]);
    let b = team(&c, t, &[person(&c, t, "B")]);
    let m = game(&c, t, 1, a, Some(b), "draft");
    play(&c, m, 1, 1, 1);
    revert_result_impl(&c, m).unwrap();
    assert_eq!(stats(&c, a), (0, 0, 0, 0, 0));
    assert_eq!(stats(&c, b), (0, 0, 0, 0, 0));
}

#[test]
fn revert_undoes_player_statistics_in_rotating() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = mk(&c, "rotating", "running", 2, &Scoring::sueca());
    let p1 = person(&c, t, "A1"); let p2 = person(&c, t, "A2");
    let a = team(&c, t, &[p1, p2]);
    let b = team(&c, t, &[person(&c, t, "B1"), person(&c, t, "B2")]);
    let m = game(&c, t, 1, a, Some(b), "draft");
    play(&c, m, 1, 90, 30);
    revert_result_impl(&c, m).unwrap();
    assert_eq!(pstats(&c, p1), (0, 0, 0, 0, 0));
    assert_eq!(pstats(&c, p2), (0, 0, 0, 0, 0));
}

#[test]
fn revert_is_refused_on_an_unfinished_match() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let (_, _, _, m) = two_team_tournament(&c);
    live(&c, m, 1);
    expect_validation(revert_result_impl(&c, m), "resultados lançados");
}

#[test]
fn revert_is_refused_on_a_bye() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = mk(&c, "fixed_pairs", "running", 1, &Scoring::free());
    let a = team(&c, t, &[person(&c, t, "A")]);
    c.execute("INSERT INTO matches (tournament_id,round,table_no,team_a_id,team_b_id,score_a,status,result_type)
               VALUES (?1,1,0,?2,NULL,1,'finished','bye')", params![t, a]).unwrap();
    let m = c.last_insert_rowid();
    expect_validation(revert_result_impl(&c, m), "Isenções");
}

#[test]
fn revert_in_open_formats_only_allows_the_last_round() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let (t, a, b, m1) = two_team_tournament(&c);
    play(&c, m1, 1, 2, 0);
    let m2 = game(&c, t, 2, a, Some(b), "draft");
    play(&c, m2, 1, 2, 0);
    expect_validation(revert_result_impl(&c, m1), "última ronda");
    assert!(revert_result_impl(&c, m2).is_ok());
}

#[test]
fn revert_in_a_league_allows_any_jornada() {
    // O calendário está todo gerado - corrigir a jornada 1 é legítimo.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "league", Some(1), None);
    for l in ["A", "B", "C"] { api_team(&c, t.id, 1, l); }
    let ms = start_tournament_impl(&c, t.id).unwrap();
    let real: Vec<&Match> = ms.iter().filter(|m| m.result_type.is_none()).collect();
    for (i, m) in real.iter().enumerate() { play(&c, m.id, (i + 1) as i64, 2, 1); }
    assert!(revert_result_impl(&c, real[0].id).is_ok());
}

#[test]
fn revert_in_knockout_clears_the_propagated_slot() {
    // Jogo par → limpa o lado A do jogo seguinte.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create_free(&c, "duel", None);
    for l in ["A", "B", "C", "D"] { api_team(&c, t.id, 1, l); }
    let ms = start_tournament_impl(&c, t.id).unwrap();
    let r1: Vec<&Match> = ms.iter().filter(|m| m.round == 1).collect();
    let final_m = ms.iter().find(|m| m.round == 2).unwrap();
    play(&c, r1[0].id, 1, 3, 0);
    assert!(match_row(&c, final_m.id).team_a_id > 0);
    revert_result_impl(&c, r1[0].id).unwrap();
    assert_eq!(match_row(&c, final_m.id).team_a_id, 0);
}

#[test]
fn revert_in_knockout_clears_the_b_slot_for_odd_positions() {
    // Jogo ímpar → limpa o lado B do jogo seguinte.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create_free(&c, "duel", None);
    for l in ["A", "B", "C", "D"] { api_team(&c, t.id, 1, l); }
    let ms = start_tournament_impl(&c, t.id).unwrap();
    let r1: Vec<&Match> = ms.iter().filter(|m| m.round == 1).collect();
    let final_m = ms.iter().find(|m| m.round == 2).unwrap();
    play(&c, r1[1].id, 2, 0, 3);
    assert!(match_row(&c, final_m.id).team_b_id.is_some());
    revert_result_impl(&c, r1[1].id).unwrap();
    assert!(match_row(&c, final_m.id).team_b_id.is_none());
}

#[test]
fn revert_is_blocked_when_the_next_bracket_game_started() {
    // Não se desfaz uma meia-final com a final já em curso.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create_free(&c, "duel", None);
    for l in ["A", "B", "C", "D"] { api_team(&c, t.id, 1, l); }
    let ms = start_tournament_impl(&c, t.id).unwrap();
    let r1: Vec<&Match> = ms.iter().filter(|m| m.round == 1).collect();
    let final_m = ms.iter().find(|m| m.round == 2).unwrap();
    play(&c, r1[0].id, 1, 3, 0);
    play(&c, r1[1].id, 2, 3, 0);
    live(&c, final_m.id, 1);
    expect_validation(revert_result_impl(&c, r1[0].id), "seguinte");
}

#[test]
fn revert_the_final_is_allowed_and_reopens_the_tournament() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create_free(&c, "duel", None);
    api_team(&c, t.id, 1, "A");
    api_team(&c, t.id, 1, "B");
    let ms = start_tournament_impl(&c, t.id).unwrap();
    play(&c, ms[0].id, 1, 3, 0);
    assert_eq!(tourn_status(&c, t.id), "finished");
    revert_result_impl(&c, ms[0].id).unwrap();
    assert_eq!(tourn_status(&c, t.id), "running");
    let finished: Option<i64> = c.query_row(
        &format!("SELECT finished_at FROM tournaments WHERE id={}", t.id), [], |r| r.get(0)).unwrap();
    assert!(finished.is_none());
}

#[test]
fn revert_missing_match() {
    let d = db();
    let c = d.conn.lock().unwrap();
    expect_not_found(revert_result_impl(&c, 9999));
}

#[test]
fn revert_writes_an_audit_entry() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let (_, _, _, m) = two_team_tournament(&c);
    play(&c, m, 1, 2, 0);
    revert_result_impl(&c, m).unwrap();
    assert!(list_audit_log_impl(&c, None).unwrap().iter().any(|e| e.action == "revert_result"));
}

// ════════════════════════════════════════════════════════════════════════════
//  14 - PRÓXIMA RONDA E FECHO DO TORNEIO
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn round_is_refused_while_games_are_open() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let (_, _, _, m) = two_team_tournament(&c);
    live(&c, m, 1);
    expect_validation(next_round_impl(&c, {
        c.query_row("SELECT tournament_id FROM matches WHERE id=?1", params![m], |r| r.get(0)).unwrap()
    }), "por terminar");
}

#[test]
fn round_is_refused_in_knockout() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = mk(&c, "knockout", "running", 1, &Scoring::free());
    expect_validation(next_round_impl(&c, t), "avança sozinha");
}

#[test]
fn round_is_refused_in_a_league() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = mk(&c, "league", "running", 1, &Scoring::free());
    expect_validation(next_round_impl(&c, t), "jornadas geradas");
}

#[test]
fn round_is_refused_when_not_running() {
    let d = db();
    let c = d.conn.lock().unwrap();
    for st in ["registration", "finished", "aborted"] {
        let t = mk(&c, "fixed_pairs", st, 1, &Scoring::free());
        expect_validation(next_round_impl(&c, t), "não está a decorrer");
    }
}

#[test]
fn round_generates_the_next_number_and_resets_tables() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let (t, _, _, m) = two_team_tournament(&c);
    play(&c, m, 1, 2, 0);
    let next = next_round_impl(&c, t).unwrap();
    assert_eq!(next.len(), 1);
    assert_eq!(next[0].round, 2);
    assert_eq!(next[0].table_no, 0);
    assert_eq!(next[0].status, "draft");
}

#[test]
fn round_by_wins_closes_the_tournament() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let s = Scoring { target_wins: 3, ..Scoring::sueca() };
    let t = mk(&c, "fixed_pairs", "running", 1, &s);
    let a = team(&c, t, &[person(&c, t, "A")]);
    let b = team(&c, t, &[person(&c, t, "B")]);
    c.execute("UPDATE teams SET wins=3 WHERE id=?1", params![a]).unwrap();
    game(&c, t, 1, a, Some(b), "finished");
    expect_validation(next_round_impl(&c, t), "3 vitórias");
    assert_eq!(tourn_status(&c, t), "finished");
}

#[test]
fn round_by_points_uses_the_configured_table() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let s = Scoring { win_points: 3, draw_points: 1, loss_points: 0,
        victory: Victory::Points, target_wins: 4, ..Scoring::free() };
    let t = mk(&c, "fixed_pairs", "running", 1, &s);
    let a = team(&c, t, &[person(&c, t, "A")]);
    let b = team(&c, t, &[person(&c, t, "B")]);
    c.execute("UPDATE teams SET wins=1, draws=1 WHERE id=?1", params![a]).unwrap();
    game(&c, t, 1, a, Some(b), "finished");
    expect_validation(next_round_impl(&c, t), "4 pontos");
}

#[test]
fn round_by_points_with_a_custom_table() {
    // Tabela 5/2/0, alvo 12: 2V+1E = 12 → fecha.
    let d = db();
    let c = d.conn.lock().unwrap();
    let s = Scoring { win_points: 5, draw_points: 2, loss_points: 0,
        victory: Victory::Points, target_wins: 12, ..Scoring::free() };
    let t = mk(&c, "fixed_pairs", "running", 1, &s);
    let a = team(&c, t, &[person(&c, t, "A")]);
    let b = team(&c, t, &[person(&c, t, "B")]);
    c.execute("UPDATE teams SET wins=2, draws=1 WHERE id=?1", params![a]).unwrap();
    game(&c, t, 1, a, Some(b), "finished");
    expect_validation(next_round_impl(&c, t), "12 pontos");
}

#[test]
fn round_by_rounds_closes_after_n_rounds() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let s = Scoring { victory: Victory::Rounds, target_wins: 2, ..Scoring::free() };
    let t = mk(&c, "fixed_pairs", "running", 1, &s);
    let a = team(&c, t, &[person(&c, t, "A")]);
    let b = team(&c, t, &[person(&c, t, "B")]);
    game(&c, t, 2, a, Some(b), "finished");
    expect_validation(next_round_impl(&c, t), "2 rondas");
}

#[test]
fn round_by_rounds_keeps_going_before_the_target() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let s = Scoring { victory: Victory::Rounds, target_wins: 3, ..Scoring::free() };
    let t = mk(&c, "fixed_pairs", "running", 1, &s);
    let a = team(&c, t, &[person(&c, t, "A")]);
    let b = team(&c, t, &[person(&c, t, "B")]);
    game(&c, t, 1, a, Some(b), "finished");
    assert_eq!(next_round_impl(&c, t).unwrap()[0].round, 2);
}

#[test]
fn round_rotating_makes_new_teams_without_repeating_partners() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "rotating", Some(2), None);
    people(&c, t.id, 8);
    let r1 = start_tournament_impl(&c, t.id).unwrap();
    for (i, m) in r1.iter().enumerate() { play(&c, m.id, (i + 1) as i64, 80, 40); }
    let before: HashSet<(i64, i64)> = {
        let mut s = c.prepare("SELECT player_a_id, player_b_id FROM partnerships").unwrap();
        let rows = s.query_map([], |r| Ok(engine::canonical(r.get(0)?, r.get(1)?))).unwrap();
        rows.collect::<Result<_, _>>().unwrap()
    };
    let r2 = next_round_impl(&c, t.id).unwrap();
    assert_eq!(r2.len(), 2);
    let after: Vec<(i64, i64)> = {
        let mut s = c.prepare("SELECT player_a_id, player_b_id FROM partnerships WHERE round=2").unwrap();
        let rows = s.query_map([], |r| Ok(engine::canonical(r.get(0)?, r.get(1)?))).unwrap();
        rows.collect::<Result<_, _>>().unwrap()
    };
    assert_eq!(after.len(), 4);
    for pair in after { assert!(!before.contains(&pair), "parceria repetida {:?}", pair); }
}

#[test]
fn round_rotating_keeps_the_individual_standings() {
    // 4 pessoas → 2 equipas → 1 jogo: 2 vencedores e 2 vencidos, do lado das pessoas.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "rotating", Some(2), None);
    people(&c, t.id, 4);
    let r1 = start_tournament_impl(&c, t.id).unwrap();
    play(&c, r1[0].id, 1, 70, 50);
    next_round_impl(&c, t.id).unwrap();
    assert_eq!(count(&c, "SELECT SUM(wins) FROM players"), 2);
    assert_eq!(count(&c, "SELECT SUM(losses) FROM players"), 2);
}

#[test]
fn round_rotating_byes_a_group_when_odd() {
    // 6 pessoas, equipas de 2 → 3 equipas → 1 jogo + 1 equipa isenta.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "rotating", Some(2), None);
    people(&c, t.id, 6);
    let r1 = start_tournament_impl(&c, t.id).unwrap();
    assert_eq!(r1.len(), 2);
    assert_eq!(r1.iter().filter(|m| m.result_type.as_deref() == Some("bye")).count(), 1);
}

#[test]
fn round_rotating_bye_credits_the_players() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "rotating", Some(2), None);
    people(&c, t.id, 6);
    start_tournament_impl(&c, t.id).unwrap();
    assert_eq!(count(&c, "SELECT SUM(wins) FROM players"), 2);
}

#[test]
fn round_rotating_closes_on_individual_wins() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "rotating", Some(2), Some(ScoringPatch { target_wins: Some(1), ..Default::default() }));
    people(&c, t.id, 4);
    let r1 = start_tournament_impl(&c, t.id).unwrap();
    play(&c, r1[0].id, 1, 80, 40);
    expect_validation(next_round_impl(&c, t.id), "1 vitórias");
}

#[test]
fn round_fixed_teams_byes_the_odd_team_again() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create_free(&c, "fixed_teams", Some(1));
    for l in ["A", "B", "C"] { api_team(&c, t.id, 1, l); }
    let r1 = start_tournament_impl(&c, t.id).unwrap();
    for m in r1.iter().filter(|m| m.status != "finished") { play(&c, m.id, 1, 2, 0); }
    let r2 = next_round_impl(&c, t.id).unwrap();
    assert_eq!(r2.iter().filter(|m| m.result_type.as_deref() == Some("bye")).count(), 1);
}

#[test]
fn round_generates_a_rematch_when_nothing_else_is_possible() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let (t, _, _, m) = two_team_tournament(&c);
    play(&c, m, 1, 2, 0);
    let r2 = next_round_impl(&c, t).unwrap();
    assert_eq!(r2.len(), 1);
}

#[test]
fn round_writes_an_audit_entry_with_the_number() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let (t, _, _, m) = two_team_tournament(&c);
    play(&c, m, 1, 2, 0);
    next_round_impl(&c, t).unwrap();
    assert!(list_audit_log_impl(&c, None).unwrap().iter()
        .any(|e| e.action == "next_round" && e.detail.as_deref() == Some("round=2")));
}

// ════════════════════════════════════════════════════════════════════════════
//  15 - REINICIAR
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn restart_keeps_manually_registered_teams() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "knockout", Some(2), None);
    api_team(&c, t.id, 2, "A");
    api_team(&c, t.id, 2, "B");
    let ms = start_tournament_impl(&c, t.id).unwrap();
    play(&c, ms[0].id, 1, 3, 1);
    restart_tournament_impl(&c, t.id, false).unwrap();
    assert_eq!(count(&c, "SELECT COUNT(*) FROM matches"), 0);
    assert_eq!(list_teams_impl(&c, t.id).unwrap().len(), 2);
    assert_eq!(count(&c, "SELECT SUM(wins) FROM teams"), 0);
    assert_eq!(tourn_status(&c, t.id), "registration");
}

#[test]
fn restart_dissolves_generated_teams_but_keeps_people() {
    let d = db();
    let c = d.conn.lock().unwrap();
    for preset in ["draw_once", "rotating"] {
        let t = create(&c, preset, Some(2), None);
        people(&c, t.id, 8);
        start_tournament_impl(&c, t.id).unwrap();
        restart_tournament_impl(&c, t.id, false).unwrap();
        assert_eq!(count(&c, &format!("SELECT COUNT(*) FROM teams WHERE tournament_id={}", t.id)), 0);
        assert_eq!(load_players(&c, t.id).unwrap().len(), 8);
        assert_eq!(count(&c, &format!("SELECT COUNT(*) FROM partnerships WHERE tournament_id={}", t.id)), 0);
    }
}

#[test]
fn restart_resets_player_statistics() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "rotating", Some(2), None);
    people(&c, t.id, 4);
    let ms = start_tournament_impl(&c, t.id).unwrap();
    play(&c, ms[0].id, 1, 80, 40);
    restart_tournament_impl(&c, t.id, false).unwrap();
    assert_eq!(count(&c, "SELECT SUM(wins)+SUM(losses)+SUM(points_for) FROM players"), 0);
}

#[test]
fn restart_with_a_new_seed_changes_the_draw() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "draw_once", Some(2), None);
    let before: u64 = c.query_row(&format!("SELECT seed FROM tournaments WHERE id={}", t.id), [], |r| r.get(0)).unwrap();
    restart_tournament_impl(&c, t.id, true).unwrap();
    let after: u64 = c.query_row(&format!("SELECT seed FROM tournaments WHERE id={}", t.id), [], |r| r.get(0)).unwrap();
    assert_ne!(before, after);
}

#[test]
fn restart_without_shuffle_keeps_the_seed() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "draw_once", Some(2), None);
    let before: u64 = c.query_row(&format!("SELECT seed FROM tournaments WHERE id={}", t.id), [], |r| r.get(0)).unwrap();
    restart_tournament_impl(&c, t.id, false).unwrap();
    let after: u64 = c.query_row(&format!("SELECT seed FROM tournaments WHERE id={}", t.id), [], |r| r.get(0)).unwrap();
    assert_eq!(before, after);
}

#[test]
fn restart_clears_the_finish_timestamp() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "league", Some(1), None);
    api_team(&c, t.id, 1, "A");
    api_team(&c, t.id, 1, "B");
    let ms = start_tournament_impl(&c, t.id).unwrap();
    play(&c, ms[0].id, 1, 2, 1);
    assert_eq!(tourn_status(&c, t.id), "finished");
    restart_tournament_impl(&c, t.id, false).unwrap();
    let finished: Option<i64> = c.query_row(
        &format!("SELECT finished_at FROM tournaments WHERE id={}", t.id), [], |r| r.get(0)).unwrap();
    assert!(finished.is_none());
}

#[test]
fn restart_missing_tournament() {
    let d = db();
    let c = d.conn.lock().unwrap();
    expect_not_found(restart_tournament_impl(&c, 9999, false));
}

// ════════════════════════════════════════════════════════════════════════════
//  16 - EDITAR A DECORRER (planear o impacto, aplicar com o reset certo)
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn edit_rename_needs_no_reset() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "league", Some(1), None);
    api_team(&c, t.id, 1, "A");
    api_team(&c, t.id, 1, "B");
    start_tournament_impl(&c, t.id).unwrap();
    let patch = TournamentPatch { name: Some("Novo Nome".into()), ..empty_patch() };
    let plan = plan_tournament_update_impl(&c, t.id, &patch).unwrap();
    assert_eq!(plan.reset, "none");
    assert!(!plan.structural);
    let updated = update_tournament_impl(&c, t.id, patch, None).unwrap();
    assert_eq!(updated.name, "Novo Nome");
    assert_eq!(updated.status, "running");
}

#[test]
fn edit_target_only_needs_no_reset() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "fixed_teams", Some(1), None);
    api_team(&c, t.id, 1, "A");
    api_team(&c, t.id, 1, "B");
    start_tournament_impl(&c, t.id).unwrap();
    let patch = TournamentPatch { scoring: Some(ScoringPatch { target_wins: Some(20), ..Default::default() }), ..empty_patch() };
    assert_eq!(plan_tournament_update_impl(&c, t.id, &patch).unwrap().reset, "none");
    let updated = update_tournament_impl(&c, t.id, patch, None).unwrap();
    assert!(updated.config_json.contains("\"target_wins\":20"));
}

#[test]
fn edit_points_table_needs_no_reset() {
    // Mudar quanto vale ganhar não invalida os marcadores já lançados.
    let d = db();
    let tid = with(&d, |c| {
        let s = Scoring { allow_draws: true, ..Scoring::free() };
        let t = mk(c, "league", "running", 1, &s);
        let a = team(c, t, &[person(c, t, "A")]);
        let b = team(c, t, &[person(c, t, "B")]);
        let m = game(c, t, 1, a, Some(b), "draft");
        // Jornada por jogar: a liga não fecha sozinha ao lançar o primeiro resultado.
        game(c, t, 2, a, Some(b), "draft");
        play(c, m, 1, 2, 1);
        assert_eq!(scores(c, m), (2, 1));
        t
    });
    let c = d.conn.lock().unwrap();
    let patch = TournamentPatch {
        scoring: Some(ScoringPatch { win_points: Some(5), ..Default::default() }), ..empty_patch() };
    assert_eq!(plan_tournament_update_impl(&c, tid, &patch).unwrap().reset, "none");
    let updated = update_tournament_impl(&c, tid, patch, None).unwrap();
    assert!(updated.config_json.contains("\"win_points\":5"));
    assert_eq!(updated.status, "running");
}

#[test]
fn edit_enabling_draws_needs_no_reset() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = mk(&c, "league", "running", 1, &Scoring::free());
    let patch = TournamentPatch { scoring: Some(ScoringPatch { allow_draws: Some(true), ..Default::default() }), ..empty_patch() };
    assert_eq!(plan_tournament_update_impl(&c, t, &patch).unwrap().reset, "none");
}

#[test]
fn edit_disabling_draws_with_draws_on_record_requires_a_reset() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let s = Scoring { allow_draws: true, ..Scoring::free() };
    let t = mk(&c, "league", "running", 1, &s);
    let a = team(&c, t, &[person(&c, t, "A")]);
    let b = team(&c, t, &[person(&c, t, "B")]);
    let m = game(&c, t, 1, a, Some(b), "draft");
    play(&c, m, 1, 1, 1);
    let patch = TournamentPatch { scoring: Some(ScoringPatch { allow_draws: Some(false), ..Default::default() }), ..empty_patch() };
    let plan = plan_tournament_update_impl(&c, t, &patch).unwrap();
    assert_eq!(plan.reset, "matches");
    assert!(plan.reasons.iter().any(|r| r.contains("empates")));
}

#[test]
fn edit_disabling_draws_without_any_result_is_free() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let s = Scoring { allow_draws: true, ..Scoring::free() };
    let t = mk(&c, "league", "running", 1, &s);
    let patch = TournamentPatch { scoring: Some(ScoringPatch { allow_draws: Some(false), ..Default::default() }), ..empty_patch() };
    assert_eq!(plan_tournament_update_impl(&c, t, &patch).unwrap().reset, "none");
}

#[test]
fn edit_changing_the_ruler_with_results_requires_a_reset() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = mk(&c, "league", "running", 1, &Scoring::sueca());
    let a = team(&c, t, &[person(&c, t, "A")]);
    let b = team(&c, t, &[person(&c, t, "B")]);
    let m = game(&c, t, 1, a, Some(b), "draft");
    play(&c, m, 1, 70, 50);
    let patch = TournamentPatch { scoring: Some(ScoringPatch { mode: Some(ScoreMode::Free), ..Default::default() }), ..empty_patch() };
    let plan = plan_tournament_update_impl(&c, t, &patch).unwrap();
    assert_eq!(plan.reset, "matches");
    assert!(plan.finished_lost >= 1);
    assert!(update_tournament_impl(&c, t, patch.clone(), None).is_err());
    let updated = update_tournament_impl(&c, t, patch, Some("matches".into())).unwrap();
    assert!(updated.config_json.contains("\"score_mode\":\"free\""));
    assert_eq!(updated.status, "registration");
}

#[test]
fn edit_changing_the_unit_requires_a_reset() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = mk(&c, "league", "running", 3, &Scoring::free());
    let a = team(&c, t, &[person(&c, t, "A1"), person(&c, t, "A2"), person(&c, t, "A3")]);
    let b = team(&c, t, &[person(&c, t, "B1"), person(&c, t, "B2"), person(&c, t, "B3")]);
    let m = game(&c, t, 1, a, Some(b), "draft");
    play(&c, m, 1, 2, 1);
    let patch = TournamentPatch { scoring: Some(ScoringPatch { unit: Some(ScoreUnit::Player), ..Default::default() }), ..empty_patch() };
    assert_eq!(plan_tournament_update_impl(&c, t, &patch).unwrap().reset, "matches");
}

#[test]
fn edit_changing_the_target_requires_a_reset() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = mk(&c, "fixed_pairs", "running", 1, &Scoring::race(11));
    let a = team(&c, t, &[person(&c, t, "A")]);
    let b = team(&c, t, &[person(&c, t, "B")]);
    let m = game(&c, t, 1, a, Some(b), "draft");
    play(&c, m, 1, 11, 5);
    let patch = TournamentPatch { scoring: Some(ScoringPatch { target: Some(21), ..Default::default() }), ..empty_patch() };
    assert_eq!(plan_tournament_update_impl(&c, t, &patch).unwrap().reset, "matches");
}

#[test]
fn edit_changing_the_target_in_free_mode_is_free() {
    // Em marcador livre o alvo não é usado - mexer nele não invalida nada.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = mk(&c, "league", "running", 1, &Scoring::free());
    let a = team(&c, t, &[person(&c, t, "A")]);
    let b = team(&c, t, &[person(&c, t, "B")]);
    let m = game(&c, t, 1, a, Some(b), "draft");
    play(&c, m, 1, 2, 1);
    let patch = TournamentPatch { scoring: Some(ScoringPatch { target: Some(99), ..Default::default() }), ..empty_patch() };
    assert_eq!(plan_tournament_update_impl(&c, t, &patch).unwrap().reset, "none");
}

#[test]
fn edit_mode_within_the_same_category_restarts_matches_only() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "league", Some(1), None);
    api_team(&c, t.id, 1, "A");
    api_team(&c, t.id, 1, "B");
    start_tournament_impl(&c, t.id).unwrap();
    let patch = TournamentPatch { mode: Some("knockout".into()), ..empty_patch() };
    let plan = plan_tournament_update_impl(&c, t.id, &patch).unwrap();
    assert_eq!(plan.reset, "matches");
    assert_eq!(plan.teams_lost, 0);
    let updated = update_tournament_impl(&c, t.id, patch, Some("matches".into())).unwrap();
    assert_eq!(updated.mode, "knockout");
    assert_eq!(list_teams_impl(&c, t.id).unwrap().len(), 2);
}

#[test]
fn edit_from_teams_to_a_draw_format_dissolves_the_roster() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "fixed_teams", Some(2), None);
    api_team(&c, t.id, 2, "A");
    api_team(&c, t.id, 2, "B");
    start_tournament_impl(&c, t.id).unwrap();
    let patch = TournamentPatch { mode: Some("rotating".into()), ..empty_patch() };
    let plan = plan_tournament_update_impl(&c, t.id, &patch).unwrap();
    assert_eq!(plan.reset, "roster");
    assert_eq!(plan.players_kept, 4);
    assert_eq!(plan.teams_lost, 2);
    update_tournament_impl(&c, t.id, patch, Some("roster".into())).unwrap();
    assert_eq!(count(&c, "SELECT COUNT(*) FROM teams"), 0);
    assert_eq!(load_players(&c, t.id).unwrap().len(), 4);
}

#[test]
fn edit_from_a_draw_format_to_teams_dissolves_the_roster() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "draw_once", Some(2), None);
    people(&c, t.id, 8);
    start_tournament_impl(&c, t.id).unwrap();
    let patch = TournamentPatch { mode: Some("fixed_pairs".into()), ..empty_patch() };
    let plan = plan_tournament_update_impl(&c, t.id, &patch).unwrap();
    assert_eq!(plan.reset, "roster");
    update_tournament_impl(&c, t.id, patch, Some("roster".into())).unwrap();
    assert_eq!(count(&c, "SELECT COUNT(*) FROM teams"), 0);
    assert_eq!(load_players(&c, t.id).unwrap().len(), 8);
}

#[test]
fn edit_growing_the_team_size_dissolves_mismatched_teams() {
    // O caso real: torneio 2v2 passa a 5v5 - as duplas não servem.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "fixed_teams", Some(2), None);
    api_team(&c, t.id, 2, "A");
    api_team(&c, t.id, 2, "B");
    let patch = TournamentPatch { team_size: Some(5), ..empty_patch() };
    let plan = plan_tournament_update_impl(&c, t.id, &patch).unwrap();
    assert_eq!(plan.reset, "roster");
    assert_eq!(plan.new_team_size, 5);
    let updated = update_tournament_impl(&c, t.id, patch, Some("roster".into())).unwrap();
    assert!(updated.config_json.contains("\"team_size\":5"));
    assert_eq!(count(&c, "SELECT COUNT(*) FROM teams"), 0);
    // E agora o formulário aceita 5 nomes.
    assert!(add_team_impl(&c, t.id, (1..=5).map(|i| format!("N{}", i)).collect(), None).is_ok());
}

#[test]
fn edit_changing_size_in_a_draw_format_only_restarts_matches() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "rotating", Some(2), None);
    people(&c, t.id, 12);
    start_tournament_impl(&c, t.id).unwrap();
    let patch = TournamentPatch { team_size: Some(3), ..empty_patch() };
    let plan = plan_tournament_update_impl(&c, t.id, &patch).unwrap();
    assert_eq!(plan.reset, "matches");
    update_tournament_impl(&c, t.id, patch, Some("matches".into())).unwrap();
    assert_eq!(count(&c, "SELECT COUNT(*) FROM teams"), 0);
    assert_eq!(load_players(&c, t.id).unwrap().len(), 12);
}

#[test]
fn edit_size_change_with_no_teams_is_free() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "knockout", Some(2), None);
    let patch = TournamentPatch { team_size: Some(11), ..empty_patch() };
    assert_eq!(plan_tournament_update_impl(&c, t.id, &patch).unwrap().reset, "none");
    let updated = update_tournament_impl(&c, t.id, patch, None).unwrap();
    assert!(updated.config_json.contains("\"team_size\":11"));
}

#[test]
fn edit_refuses_to_apply_without_the_required_reset() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "fixed_teams", Some(2), None);
    api_team(&c, t.id, 2, "A");
    api_team(&c, t.id, 2, "B");
    start_tournament_impl(&c, t.id).unwrap();
    let patch = TournamentPatch { mode: Some("rotating".into()), ..empty_patch() };
    expect_validation(update_tournament_impl(&c, t.id, patch.clone(), None), "reiniciar o plantel");
    expect_validation(update_tournament_impl(&c, t.id, patch, Some("matches".into())), "reiniciar o plantel");
}

#[test]
fn edit_accepts_a_bigger_reset_than_required() {
    // "Dissolver equipas" numa alteração que só exigia reiniciar jogos.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "league", Some(1), None);
    api_team(&c, t.id, 1, "A");
    api_team(&c, t.id, 1, "B");
    start_tournament_impl(&c, t.id).unwrap();
    let patch = TournamentPatch { mode: Some("knockout".into()), ..empty_patch() };
    update_tournament_impl(&c, t.id, patch, Some("roster".into())).unwrap();
    assert_eq!(count(&c, "SELECT COUNT(*) FROM teams"), 0);
}

#[test]
fn edit_granting_a_reset_with_no_pending_change_still_resets() {
    // Botão "Reiniciar jogos" sem alterações pendentes.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "league", Some(1), None);
    api_team(&c, t.id, 1, "A");
    api_team(&c, t.id, 1, "B");
    start_tournament_impl(&c, t.id).unwrap();
    update_tournament_impl(&c, t.id, empty_patch(), Some("matches".into())).unwrap();
    assert_eq!(count(&c, "SELECT COUNT(*) FROM matches"), 0);
    assert_eq!(tourn_status(&c, t.id), "registration");
    assert_eq!(list_teams_impl(&c, t.id).unwrap().len(), 2);
}

#[test]
fn edit_dissolve_keeps_people_even_with_nothing_pending() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "fixed_teams", Some(2), None);
    api_team(&c, t.id, 2, "A");
    api_team(&c, t.id, 2, "B");
    update_tournament_impl(&c, t.id, empty_patch(), Some("roster".into())).unwrap();
    assert_eq!(count(&c, "SELECT COUNT(*) FROM teams"), 0);
    assert_eq!(load_players(&c, t.id).unwrap().len(), 4);
}

#[test]
fn edit_validates_the_new_size() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "knockout", Some(2), None);
    expect_validation(
        plan_tournament_update_impl(&c, t.id, &TournamentPatch { team_size: Some(12), ..empty_patch() }),
        "entre 1 e 11");
    let r = create(&c, "rotating", Some(2), None);
    expect_validation(
        plan_tournament_update_impl(&c, r.id, &TournamentPatch { team_size: Some(1), ..empty_patch() }),
        "entre 2 e 11");
}

#[test]
fn edit_validates_the_new_mode() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "knockout", Some(2), None);
    expect_validation(
        plan_tournament_update_impl(&c, t.id, &TournamentPatch { mode: Some("banana".into()), ..empty_patch() }),
        "Formato inválido");
}

#[test]
fn edit_validates_the_new_scoring() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "league", Some(2), None);
    expect_validation(
        plan_tournament_update_impl(&c, t.id, &TournamentPatch {
            scoring: Some(ScoringPatch { win_points: Some(0), draw_points: Some(0), loss_points: Some(0), ..Default::default() }),
            ..empty_patch() }),
        "Ganhar tem de valer mais");
}

#[test]
fn edit_normalises_scoring_for_the_new_mode() {
    // Liga → Eliminatória desliga os empates automaticamente.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "league", Some(1), None);
    api_team(&c, t.id, 1, "A");
    api_team(&c, t.id, 1, "B");
    let patch = TournamentPatch { mode: Some("knockout".into()), ..empty_patch() };
    let updated = update_tournament_impl(&c, t.id, patch, Some("matches".into())).unwrap();
    assert!(updated.config_json.contains("\"allow_draws\":false"));
}

#[test]
fn edit_keeps_extra_config_and_adds_new_keys() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create_tournament_impl(&c, CreateTournamentInput {
        preset_id: "duel".into(), name: "X".into(), mode: None, target_wins: None,
        team_size: None, scoring: None,
        extra_config: Some(serde_json::json!({ "venue": "Café" })),
    }).unwrap();
    let patch = TournamentPatch {
        extra_config: Some(serde_json::json!({ "organiser": "Miguel" })), ..empty_patch() };
    let updated = update_tournament_impl(&c, t.id, patch, None).unwrap();
    assert!(updated.config_json.contains("Café"));
    assert!(updated.config_json.contains("Miguel"));
}

#[test]
fn edit_extra_config_cannot_override_team_size() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "duel", Some(1), None);
    let patch = TournamentPatch {
        extra_config: Some(serde_json::json!({ "team_size": 99, "score_mode": "split" })), ..empty_patch() };
    let updated = update_tournament_impl(&c, t.id, patch, None).unwrap();
    assert!(updated.config_json.contains("\"team_size\":1"));
    assert!(updated.config_json.contains("\"score_mode\":\"race\""));
}

#[test]
fn edit_on_a_finished_tournament_can_still_rename() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "duel", None, None);
    api_team(&c, t.id, 1, "A");
    api_team(&c, t.id, 1, "B");
    let ms = start_tournament_impl(&c, t.id).unwrap();
    play(&c, ms[0].id, 1, 11, 5);
    let patch = TournamentPatch { name: Some("Taça Arquivada".into()), ..empty_patch() };
    let updated = update_tournament_impl(&c, t.id, patch, None).unwrap();
    assert_eq!(updated.status, "finished");
    assert_eq!(updated.name, "Taça Arquivada");
}

#[test]
fn edit_plan_reports_the_damage_accurately() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "league", Some(1), None);
    for l in ["A", "B", "C"] { api_team(&c, t.id, 1, l); }
    let ms = start_tournament_impl(&c, t.id).unwrap();
    let real: Vec<&Match> = ms.iter().filter(|m| m.result_type.is_none()).collect();
    play(&c, real[0].id, 1, 2, 1);
    let patch = TournamentPatch { mode: Some("knockout".into()), ..empty_patch() };
    let plan = plan_tournament_update_impl(&c, t.id, &patch).unwrap();
    assert_eq!(plan.matches_lost, ms.len() as i64);
    assert_eq!(plan.finished_lost, ms.len() as i64 - 2); // 3 reais - 1 jogado + 3 byes
    assert!(plan.structural);
    assert!(!plan.reasons.is_empty());
}

#[test]
fn edit_writes_an_audit_entry_describing_the_reset() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "league", Some(1), None);
    api_team(&c, t.id, 1, "A");
    api_team(&c, t.id, 1, "B");
    start_tournament_impl(&c, t.id).unwrap();
    update_tournament_impl(&c, t.id, TournamentPatch { mode: Some("knockout".into()), ..empty_patch() },
        Some("matches".into())).unwrap();
    let log = list_audit_log_impl(&c, None).unwrap();
    let e = log.iter().find(|e| e.action == "update_tournament").unwrap();
    assert!(e.detail.as_deref().unwrap().contains("reset=matches"));
}

// ════════════════════════════════════════════════════════════════════════════
//  17 - EXPORTAÇÕES
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn export_csv_carries_the_ruler_in_the_header() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "golos_pessoa", Some(5), None);
    api_team(&c, t.id, 5, "A");
    api_team(&c, t.id, 5, "B");
    start_tournament_impl(&c, t.id).unwrap();
    let csv = export_tournament_csv_impl(&c, t.id).unwrap();
    assert!(csv.starts_with('\u{FEFF}'), "BOM para o Excel");
    assert!(csv.contains("# Contagem,por pessoa"));
    assert!(csv.contains("# Jogo,marcador livre"));
    assert!(csv.contains("# Pontos V/E/D,3/1/0"));
    assert!(csv.contains("=== CLASSIFICACAO ==="));
    assert!(csv.contains("=== PARTIDAS ==="));
}

#[test]
fn export_csv_describes_each_ruler_mode() {
    let d = db();
    let c = d.conn.lock().unwrap();
    for (mode, label) in [(ScoreMode::Free, "marcador livre"), (ScoreMode::Race, "primeiro a X"), (ScoreMode::Split, "total fixo")] {
        let s = Scoring { mode, target: 120, unit: ScoreUnit::Team, ..Scoring::sueca() };
        let t = mk(&c, "fixed_pairs", "running", 1, &s);
        let csv = export_tournament_csv_impl(&c, t).unwrap();
        assert!(csv.contains(label), "{:?}", mode);
    }
}

#[test]
fn export_csv_lists_individual_standings_for_rotating() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "rotating", Some(2), None);
    people(&c, t.id, 4);
    let ms = start_tournament_impl(&c, t.id).unwrap();
    play(&c, ms[0].id, 1, 80, 40);
    let csv = export_tournament_csv_impl(&c, t.id).unwrap();
    assert!(csv.contains("Pos,Pessoa,V,E,D,Pts,PF,PA,Diff"));
    assert!(csv.contains("P1") || csv.contains("P2"));
}

#[test]
fn export_csv_lists_every_member_of_a_big_team() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "knockout", Some(11), None);
    api_team(&c, t.id, 11, "Os Finos");
    api_team(&c, t.id, 11, "Rival");
    start_tournament_impl(&c, t.id).unwrap();
    let csv = export_tournament_csv_impl(&c, t.id).unwrap();
    for i in 1..=11 { assert!(csv.contains(&format!("Os Finos{}", i)), "falta o membro {}", i); }
}

#[test]
fn export_csv_escapes_commas_and_quotes() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "duel", None, None);
    add_team_impl(&c, t.id, vec!["Zé".into()], Some("Os, Finos".into())).unwrap();
    add_team_impl(&c, t.id, vec!["Ana".into()], Some("As \"Bravas\"".into())).unwrap();
    start_tournament_impl(&c, t.id).unwrap();
    let csv = export_tournament_csv_impl(&c, t.id).unwrap();
    assert!(csv.contains("\"Os, Finos\""));
    assert!(csv.contains("\"As \"\"Bravas\"\"\""));
}

#[test]
fn export_csv_marks_byes_and_undecided_slots() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "duel", None, None);
    for l in ["A", "B", "C"] { api_team(&c, t.id, 1, l); }
    start_tournament_impl(&c, t.id).unwrap();
    let csv = export_tournament_csv_impl(&c, t.id).unwrap();
    assert!(csv.contains("Isento"));
    assert!(csv.contains("A definir"));
}

#[test]
fn export_csv_shows_the_bracket_position_and_table() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "duel", None, None);
    api_team(&c, t.id, 1, "A");
    api_team(&c, t.id, 1, "B");
    let ms = start_tournament_impl(&c, t.id).unwrap();
    play(&c, ms[0].id, 7, 11, 5);
    let csv = export_tournament_csv_impl(&c, t.id).unwrap();
    assert!(csv.contains("Ronda,Pos,Mesa,Equipa A,Equipa B,A,B,Estado"));
    assert!(csv.contains(",7,"));
    assert!(csv.contains("11,5,finished"));
}

#[test]
fn export_json_has_the_full_archive_shape() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "golos_pessoa", Some(2), None);
    api_team(&c, t.id, 2, "A");
    api_team(&c, t.id, 2, "B");
    let ms = start_tournament_impl(&c, t.id).unwrap();
    play(&c, ms[0].id, 1, 3, 2);
    let v: serde_json::Value = serde_json::from_str(&export_tournament_json_impl(&c, t.id).unwrap()).unwrap();
    assert!(v["exported_at"].as_i64().unwrap() > 0);
    assert_eq!(v["tournament"]["id"], t.id);
    assert_eq!(v["tournament"]["config"]["score_unit"], "player");
    assert_eq!(v["teams"].as_array().unwrap().len(), 2);
    assert!(v["teams"][0]["members"].is_array());
    assert_eq!(v["teams"][0]["members"].as_array().unwrap().len(), 2);
    assert_eq!(v["teams"][0]["points"], 3);
    assert_eq!(v["players"].as_array().unwrap().len(), 4);
    assert_eq!(v["matches"][0]["score_a"], 6);
    assert_eq!(v["matches"][0]["score_b"], 4);
    assert!(v["matches"][0].get("bracket_position").is_some());
    assert!(v["matches"][0].get("assigned_at").is_some());
}

#[test]
fn export_json_points_follow_the_custom_table() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let s = Scoring { win_points: 5, draw_points: 2, loss_points: 1, ..Scoring::free() };
    let t = mk(&c, "league", "running", 1, &s);
    let a = team(&c, t, &[person(&c, t, "A")]);
    c.execute("UPDATE teams SET wins=2, draws=1, losses=1 WHERE id=?1", params![a]).unwrap();
    let v: serde_json::Value = serde_json::from_str(&export_tournament_json_impl(&c, t).unwrap()).unwrap();
    assert_eq!(v["teams"][0]["points"], 13);
}

#[test]
fn export_of_an_empty_tournament_still_works() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "duel", None, None);
    assert!(export_tournament_csv_impl(&c, t.id).unwrap().contains("CLASSIFICACAO"));
    let v: serde_json::Value = serde_json::from_str(&export_tournament_json_impl(&c, t.id).unwrap()).unwrap();
    assert_eq!(v["teams"].as_array().unwrap().len(), 0);
    assert_eq!(v["matches"].as_array().unwrap().len(), 0);
}

// ════════════════════════════════════════════════════════════════════════════
//  18 - BACKUP
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn backup_creates_a_readable_copy_of_the_database() {
    let dir = tmp_dir("backup");
    {
        let d = AppDb::init(&dir.join("data.sqlite3")).unwrap();
        {
            let c = d.conn.lock().unwrap();
            let t = create(&c, "duel", None, None);
            api_team(&c, t.id, 1, "A");
            api_team(&c, t.id, 1, "B");
            start_tournament_impl(&c, t.id).unwrap();
        }
        let out = manual_backup_impl(&dir).unwrap();
        assert!(std::path::Path::new(&out).exists());
        assert!(out.contains("manual-"));
        let copy = Connection::open(&out).unwrap();
        assert_eq!(count(&copy, "SELECT COUNT(*) FROM tournaments"), 1);
        assert_eq!(count(&copy, "SELECT COUNT(*) FROM teams"), 2);
        assert_eq!(count(&copy, "SELECT COUNT(*) FROM matches"), 1);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn backup_creates_the_backups_folder_if_missing() {
    let dir = tmp_dir("backup-folder");
    {
        let d = AppDb::init(&dir.join("data.sqlite3")).unwrap();
        let _ = d;
        assert!(!dir.join("backups").exists());
        manual_backup_impl(&dir).unwrap();
        assert!(dir.join("backups").is_dir());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn backup_twice_produces_two_files() {
    let dir = tmp_dir("backup-twice");
    {
        let d = AppDb::init(&dir.join("data.sqlite3")).unwrap();
        let _ = d;
        let a = manual_backup_impl(&dir).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1100));
        let b = manual_backup_impl(&dir).unwrap();
        assert_ne!(a, b);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

// ════════════════════════════════════════════════════════════════════════════
//  19 - AUDITORIA
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn audit_records_the_whole_operator_session() {
    // Uma sessão completa tem de deixar rasto de cada gesto.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "duel", None, None);
    let a = api_team(&c, t.id, 1, "A");
    api_team(&c, t.id, 1, "B");
    let ms = start_tournament_impl(&c, t.id).unwrap();
    assign_table_impl(&c, ms[0].id, 1).unwrap();
    unassign_table_impl(&c, ms[0].id).unwrap();
    assign_table_impl(&c, ms[0].id, 2).unwrap();
    start_match_impl(&c, ms[0].id).unwrap();
    result(&c, ms[0].id, 11, 5);
    revert_result_impl(&c, ms[0].id).unwrap();
    update_team_impl(&c, a.team.id, Some("Renomeada".into()), None).unwrap();
    restart_tournament_impl(&c, t.id, false).unwrap();
    let log = list_audit_log_impl(&c, None).unwrap();
    for action in ["create_tournament", "add_team", "start_tournament", "assign_table",
                   "unassign_table", "start_match", "register_result", "revert_result",
                   "update_team", "restart_tournament"] {
        assert!(log.iter().any(|e| e.action == action), "falta {}", action);
    }
    assert!(log.iter().all(|e| e.actor == "admin"));
}

#[test]
fn audit_is_newest_first() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "duel", None, None);
    api_team(&c, t.id, 1, "A");
    api_team(&c, t.id, 1, "B");
    let log = list_audit_log_impl(&c, None).unwrap();
    assert_eq!(log[0].action, "add_team");
    assert!(log.windows(2).all(|w| w[0].id > w[1].id));
}

#[test]
fn audit_limit_is_clamped() {
    let d = db();
    let c = d.conn.lock().unwrap();
    for i in 0..12 { db::audit(&c, "admin", "teste", "tournament", Some(i), None); }
    assert_eq!(list_audit_log_impl(&c, Some(0)).unwrap().len(), 1);
    assert_eq!(list_audit_log_impl(&c, Some(-5)).unwrap().len(), 1);
    assert_eq!(list_audit_log_impl(&c, Some(5)).unwrap().len(), 5);
    assert_eq!(list_audit_log_impl(&c, None).unwrap().len(), 12);
}

#[test]
fn audit_limit_caps_at_one_thousand() {
    let d = db();
    let c = d.conn.lock().unwrap();
    for i in 0..1005 { db::audit(&c, "admin", "teste", "tournament", Some(i), None); }
    assert_eq!(list_audit_log_impl(&c, Some(9999)).unwrap().len(), 1000);
}

#[test]
fn audit_survives_deleting_the_tournament() {
    // O histórico não desaparece com o torneio - é isso que o torna útil.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "duel", None, None);
    delete_tournament_impl(&c, t.id).unwrap();
    let log = list_audit_log_impl(&c, None).unwrap();
    assert!(log.iter().any(|e| e.action == "delete_tournament" && e.entity_id == Some(t.id)));
    assert!(log.iter().any(|e| e.action == "create_tournament"));
}

#[test]
fn audit_stores_the_detail_payload() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "duel", None, None);
    api_team(&c, t.id, 1, "A");
    api_team(&c, t.id, 1, "B");
    let ms = start_tournament_impl(&c, t.id).unwrap();
    assign_table_impl(&c, ms[0].id, 12).unwrap();
    let log = list_audit_log_impl(&c, None).unwrap();
    assert!(log.iter().any(|e| e.action == "assign_table" && e.detail.as_deref() == Some("table=12")));
    assert!(log.iter().any(|e| e.action == "create_tournament" && e.detail.as_deref() == Some("Taça")));
}

// ════════════════════════════════════════════════════════════════════════════
//  20 - CAMADA DE BASE DE DADOS
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn database_opens_in_wal_and_checkpoints_cleanly() {
    let dir = tmp_dir("wal");
    {
        let d = AppDb::init(&dir.join("data.sqlite3")).unwrap();
        let c = d.conn.lock().unwrap();
        let mode: String = c.query_row("PRAGMA journal_mode", [], |r| r.get(0)).unwrap();
        assert_eq!(mode.to_lowercase(), "wal");
        db::checkpoint(&c);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn database_migrations_are_idempotent() {
    let d = db();
    let mut c = d.conn.lock().unwrap();
    for _ in 0..3 { AppDb::run_migrations_on(&mut c).unwrap(); }
    assert_eq!(count(&c, "SELECT COUNT(*) FROM tournaments"), 0);
}

#[test]
fn database_reopens_an_existing_file_without_losing_data() {
    let dir = tmp_dir("reopen");
    let path = dir.join("data.sqlite3");
    {
        let d = AppDb::init(&path).unwrap();
        let c = d.conn.lock().unwrap();
        create(&c, "duel", None, None);
    }
    {
        let d = AppDb::init(&path).unwrap();
        let c = d.conn.lock().unwrap();
        assert_eq!(list_tournaments_impl(&c).unwrap().len(), 1);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn database_backfills_legacy_teams_into_team_members() {
    // BD antiga: equipas só com player_a_id/player_b_id.
    let d = db();
    let mut c = d.conn.lock().unwrap();
    let t = mk(&c, "fixed_pairs", "running", 2, &Scoring::sueca());
    let p = person(&c, t, "A");
    let q = person(&c, t, "B");
    c.execute("INSERT INTO teams (tournament_id,player_a_id,player_b_id,round_formed) VALUES (?1,?2,?3,1)",
        params![t, p, q]).unwrap();
    let tid = c.last_insert_rowid();
    assert_eq!(members_of(&c, tid).len(), 0);
    AppDb::run_migrations_on(&mut c).unwrap();
    assert_eq!(members_of(&c, tid), vec![p, q]);
}

#[test]
fn database_backfills_legacy_bracket_positions() {
    let d = db();
    let mut c = d.conn.lock().unwrap();
    let t = mk(&c, "knockout", "running", 1, &Scoring::free());
    c.execute("INSERT INTO matches (tournament_id,round,table_no,team_a_id,status) VALUES (?1,1,3,0,'draft')",
        params![t]).unwrap();
    let m = c.last_insert_rowid();
    AppDb::run_migrations_on(&mut c).unwrap();
    assert_eq!(match_row(&c, m).bracket_position, Some(3));
}

#[test]
fn database_deleting_a_tournament_cascades_everything() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "duel", None, None);
    api_team(&c, t.id, 1, "A");
    api_team(&c, t.id, 1, "B");
    start_tournament_impl(&c, t.id).unwrap();
    delete_tournament_impl(&c, t.id).unwrap();
    assert_eq!(count(&c, "SELECT COUNT(*) FROM players"), 0);
    assert_eq!(count(&c, "SELECT COUNT(*) FROM teams"), 0);
    assert_eq!(count(&c, "SELECT COUNT(*) FROM team_members"), 0);
    assert_eq!(count(&c, "SELECT COUNT(*) FROM matches"), 0);
}

#[test]
fn database_delete_missing_tournament() {
    let d = db();
    let c = d.conn.lock().unwrap();
    expect_not_found(delete_tournament_impl(&c, 9999));
}

#[test]
fn database_foreign_keys_are_enforced() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let r = c.execute("INSERT INTO players (tournament_id,name) VALUES (9999,'X')", []);
    assert!(r.is_err());
}

#[test]
fn database_team_members_primary_key_prevents_duplicates() {
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = mk(&c, "league", "running", 2, &Scoring::free());
    let p = person(&c, t, "A");
    let a = team(&c, t, &[p]);
    let r = c.execute("INSERT INTO team_members (team_id,player_id,slot) VALUES (?1,?2,2)", params![a, p]);
    assert!(r.is_err());
}

// ════════════════════════════════════════════════════════════════════════════
//  21 - SERVIDOR REMOTO (sessões, eventos, password, rate limit)
// ════════════════════════════════════════════════════════════════════════════

#[tokio::test]
async fn server_session_is_created_validated_and_revoked() {
    let st = crate::server::state::ServerState::new();
    let token = st.create_session().await;
    assert_eq!(st.validate(&token).await.unwrap().role, "admin");
    st.remove_session(&token).await;
    assert!(st.validate(&token).await.is_none());
}

#[tokio::test]
async fn server_unknown_token_is_rejected() {
    let st = crate::server::state::ServerState::new();
    assert!(st.validate("token-inventado").await.is_none());
}

#[tokio::test]
async fn server_changing_the_password_drops_every_session() {
    let st = crate::server::state::ServerState::new();
    let a = st.create_session().await;
    let b = st.create_session().await;
    st.clear_sessions().await;
    assert!(st.validate(&a).await.is_none());
    assert!(st.validate(&b).await.is_none());
}

#[tokio::test]
async fn server_broadcast_reaches_every_subscriber() {
    // É isto que faz o ecrã grande e o telemóvel atualizarem ao mesmo tempo.
    let st = crate::server::state::ServerState::new();
    let mut big_screen = st.subscribe_events();
    let mut phone = st.subscribe_events();
    st.broadcast_refresh(Some(7));
    for rx in [&mut big_screen, &mut phone] {
        match rx.recv().await.unwrap() {
            crate::server::state::ServerEvent::Refresh { tournament_id } =>
                assert_eq!(tournament_id, Some(7)),
        }
    }
}

#[tokio::test]
async fn server_global_refresh_has_no_tournament_id() {
    let st = crate::server::state::ServerState::new();
    let mut rx = st.subscribe_events();
    st.broadcast_refresh(None);
    match rx.recv().await.unwrap() {
        crate::server::state::ServerEvent::Refresh { tournament_id } =>
            assert!(tournament_id.is_none()),
    }
}

#[tokio::test]
async fn server_shutdown_signal_is_delivered() {
    let st = crate::server::state::ServerState::new();
    let mut rx = st.shutdown.subscribe();
    st.signal_shutdown();
    assert!(rx.recv().await.is_ok());
}

#[test]
fn server_login_limiter_blocks_after_five_attempts() {
    let l = crate::server::routes::LoginLimiter::new();
    let ip: std::net::IpAddr = "10.0.0.5".parse().unwrap();
    for _ in 0..5 { assert!(l.check(ip).is_ok()); }
    assert!(l.check(ip).is_err());
}

#[test]
fn server_login_limiter_is_per_ip() {
    let l = crate::server::routes::LoginLimiter::new();
    let a: std::net::IpAddr = "10.0.0.5".parse().unwrap();
    let b: std::net::IpAddr = "10.0.0.6".parse().unwrap();
    for _ in 0..5 { l.check(a).unwrap(); }
    assert!(l.check(a).is_err());
    assert!(l.check(b).is_ok());
}

#[test]
fn server_password_is_hashed_never_stored_in_clear() {
    let dir = tmp_dir("auth");
    assert!(!crate::server::auth::has_password(&dir));
    assert!(crate::server::auth::set_password(&dir, "abc").is_err());
    crate::server::auth::set_password(&dir, "mesa123").unwrap();
    assert!(crate::server::auth::has_password(&dir));
    assert!(crate::server::auth::verify_password(&dir, "mesa123"));
    assert!(!crate::server::auth::verify_password(&dir, "errada"));
    let raw = std::fs::read_to_string(dir.join("auth.json")).unwrap();
    assert!(!raw.contains("mesa123"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn server_changing_the_password_invalidates_the_old_one() {
    let dir = tmp_dir("auth-rotate");
    crate::server::auth::set_password(&dir, "mesa123").unwrap();
    crate::server::auth::set_password(&dir, "nova456").unwrap();
    assert!(!crate::server::auth::verify_password(&dir, "mesa123"));
    assert!(crate::server::auth::verify_password(&dir, "nova456"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn server_without_a_password_nobody_authenticates() {
    let dir = tmp_dir("auth-empty");
    assert!(!crate::server::auth::verify_password(&dir, ""));
    assert!(!crate::server::auth::verify_password(&dir, "qualquer"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn server_corrupt_auth_file_does_not_panic() {
    let dir = tmp_dir("auth-corrupt");
    std::fs::write(dir.join("auth.json"), "isto não é json").unwrap();
    assert!(!crate::server::auth::has_password(&dir));
    assert!(!crate::server::auth::verify_password(&dir, "x"));
    let _ = std::fs::remove_dir_all(&dir);
}

// ════════════════════════════════════════════════════════════════════════════
//  22 - CENÁRIOS PONTA-A-PONTA
//  Cada teste é uma noite inteira de torneio, do criar ao exportar.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn e2e_sueca_night_with_fixed_pairs() {
    // Cena: 4 duplas inscrevem-se, jogam 3 rondas até alguém chegar a 3 vitórias.
    // O operador atribui mesas em série, lança resultados, corrige um engano,
    // muda a mesa de um jogo e exporta no fim.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "fixed_teams", Some(2), Some(ScoringPatch { target_wins: Some(3), ..Default::default() }));
    for l in ["A", "B", "C", "D"] { api_team(&c, t.id, 2, l); }

    let mut round = start_tournament_impl(&c, t.id).unwrap();
    let mut table = 1;
    for m in &round { assign_table_impl(&c, m.id, table).unwrap(); table += 1; }
    for m in &round { start_match_impl(&c, m.id).unwrap(); }
    for m in &round { result(&c, m.id, 80, 40); }

    // Engano na primeira mesa: era 40-80, não 80-40.
    revert_result_impl(&c, round[0].id).unwrap();
    start_match_impl(&c, round[0].id).unwrap();
    result(&c, round[0].id, 40, 80);

    for _ in 0..4 {
        match next_round_impl(&c, t.id) {
            Ok(ms) => {
                round = ms;
                for (i, m) in round.iter().enumerate() { play(&c, m.id, (i + 1) as i64, 90, 30); }
            }
            Err(DbError::Validation(msg)) => {
                assert!(msg.contains("vitórias"), "{}", msg);
                break;
            }
            Err(e) => panic!("{:?}", e),
        }
    }
    assert_eq!(tourn_status(&c, t.id), "finished");
    assert!(count(&c, "SELECT MAX(wins) FROM teams") >= 3);

    let csv = export_tournament_csv_impl(&c, t.id).unwrap();
    assert!(csv.contains("total fixo"));
    let v: serde_json::Value = serde_json::from_str(&export_tournament_json_impl(&c, t.id).unwrap()).unwrap();
    assert_eq!(v["teams"].as_array().unwrap().len(), 4);
    assert!(list_audit_log_impl(&c, None).unwrap().len() > 15);
}

#[test]
fn e2e_knockout_with_byes_from_five_teams_to_the_champion() {
    // Cena: 5 equipas de 1v1, quadro de 8 com 3 byes. O campeão sai da final.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "duel", None, None);
    for l in ["A", "B", "C", "D", "E"] { api_team(&c, t.id, 1, l); }
    let all = start_tournament_impl(&c, t.id).unwrap();
    assert_eq!(all.len(), 7);

    let mut table = 1;
    for round in 1..=3u32 {
        let pending: Vec<Match> = list_matches_impl(&c, t.id).unwrap().into_iter()
            .filter(|m| m.round == round && m.status == "draft"
                && m.team_a_id > 0 && m.team_b_id.unwrap_or(0) > 0).collect();
        for m in pending {
            play(&c, m.id, table, 11, 4);
            table += 1;
        }
    }
    assert_eq!(tourn_status(&c, t.id), "finished");
    let ms = list_matches_impl(&c, t.id).unwrap();
    let champion = engine::canonical(0, 0); // placeholder para clareza
    let _ = champion;
    let final_m = ms.iter().find(|m| m.round == 3).unwrap();
    assert_eq!(final_m.status, "finished");
    let winner = if final_m.score_a > final_m.score_b { final_m.team_a_id } else { final_m.team_b_id.unwrap() };
    assert_eq!(stats(&c, winner).0, 3); // ganhou quartos, meia e final
}

#[test]
fn e2e_league_with_draws_and_a_custom_points_table() {
    // Cena: 4 equipas, todos contra todos, tabela 5/2/1 inventada pelo organizador.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "league", Some(1), Some(ScoringPatch {
        allow_draws: Some(true), win_points: Some(5), draw_points: Some(2), loss_points: Some(1),
        ..Default::default() }));
    for l in ["A", "B", "C", "D"] { api_team(&c, t.id, 1, l); }
    let ms = start_tournament_impl(&c, t.id).unwrap();
    assert_eq!(ms.len(), 6);
    for (i, m) in ms.iter().enumerate() {
        let score = if i % 3 == 0 { (2, 2) } else { (3, 1) };
        play(&c, m.id, (i + 1) as i64, score.0, score.1);
    }
    assert_eq!(tourn_status(&c, t.id), "finished");
    let standings = list_teams_impl(&c, t.id).unwrap();
    let s = Scoring { win_points: 5, draw_points: 2, loss_points: 1, ..Scoring::free() };
    let points: Vec<u32> = standings.iter()
        .map(|tw| s.points(tw.team.wins, tw.team.draws, tw.team.losses)).collect();
    assert!(points.windows(2).all(|w| w[0] >= w[1]), "classificação desordenada: {:?}", points);
    assert_eq!(count(&c, "SELECT SUM(draws) FROM teams"), 4);
}

#[test]
fn e2e_rotating_three_rounds_without_repeating_partners() {
    // Cena: 8 pessoas, duplas novas a cada ronda, classificação individual.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "rotating", Some(2), Some(ScoringPatch { target_wins: Some(99), ..Default::default() }));
    people(&c, t.id, 8);
    let mut round = start_tournament_impl(&c, t.id).unwrap();
    for (i, m) in round.iter().enumerate() { play(&c, m.id, (i + 1) as i64, 70, 50); }
    for _ in 0..2 {
        round = next_round_impl(&c, t.id).unwrap();
        for (i, m) in round.iter().enumerate() { play(&c, m.id, (i + 1) as i64, 70, 50); }
    }
    let mut s = c.prepare("SELECT player_a_id, player_b_id FROM partnerships").unwrap();
    let rows = s.query_map([], |r| Ok(engine::canonical(r.get(0)?, r.get(1)?))).unwrap();
    let pairs: Vec<(i64, i64)> = rows.collect::<Result<_, _>>().unwrap();
    let unique: HashSet<_> = pairs.iter().copied().collect();
    assert_eq!(pairs.len(), 12);
    assert_eq!(unique.len(), 12, "houve parcerias repetidas");
    assert_eq!(count(&c, "SELECT COUNT(*) FROM players"), 8);
    // 3 rondas × 2 jogos × 2 pessoas na equipa vencedora = 12 vitórias individuais.
    assert_eq!(count(&c, "SELECT SUM(wins) FROM players"), 12);
}

#[test]
fn e2e_goals_per_person_league_with_five_a_side() {
    // Cena: 3 equipas de 5, cada um conta os seus golos; a equipa soma o plantel.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "golos_pessoa", Some(5), None);
    for l in ["A", "B", "C"] { api_team(&c, t.id, 5, l); }
    let ms = start_tournament_impl(&c, t.id).unwrap();
    let real: Vec<&Match> = ms.iter().filter(|m| m.result_type.is_none()).collect();
    assert_eq!(real.len(), 3);
    for (i, m) in real.iter().enumerate() { play(&c, m.id, (i + 1) as i64, 2, 1); }
    for m in &real { assert_eq!(scores(&c, m.id), (10, 5)); }
    assert_eq!(tourn_status(&c, t.id), "finished");
    let v: serde_json::Value = serde_json::from_str(&export_tournament_json_impl(&c, t.id).unwrap()).unwrap();
    assert_eq!(v["tournament"]["config"]["score_unit"], "player");
    assert_eq!(v["players"].as_array().unwrap().len(), 15);
}

#[test]
fn e2e_change_the_format_mid_tournament_and_replay() {
    // Cena: o organizador começa em Liga com 4 equipas de 2, joga uma jornada,
    // percebe que queria Eliminatória, muda o formato (reinicia jogos), volta
    // a arrancar e chega ao campeão. Depois muda para sorteio e vê o plantel
    // dissolver-se mantendo as 8 pessoas.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "league", Some(2), None);
    for l in ["A", "B", "C", "D"] { api_team(&c, t.id, 2, l); }
    let ms = start_tournament_impl(&c, t.id).unwrap();
    play(&c, ms[0].id, 1, 3, 1);

    let patch = TournamentPatch { mode: Some("knockout".into()), ..empty_patch() };
    let plan = plan_tournament_update_impl(&c, t.id, &patch).unwrap();
    assert_eq!(plan.reset, "matches");
    expect_validation(update_tournament_impl(&c, t.id, patch.clone(), None), "reiniciar os jogos");
    update_tournament_impl(&c, t.id, patch, Some(plan.reset)).unwrap();
    assert_eq!(tourn_status(&c, t.id), "registration");
    assert_eq!(list_teams_impl(&c, t.id).unwrap().len(), 4);

    let bracket = start_tournament_impl(&c, t.id).unwrap();
    assert_eq!(bracket.len(), 3);
    let r1: Vec<&Match> = bracket.iter().filter(|m| m.round == 1).collect();
    play(&c, r1[0].id, 1, 2, 0);
    play(&c, r1[1].id, 2, 2, 0);
    let final_m = bracket.iter().find(|m| m.round == 2).unwrap();
    play(&c, final_m.id, 1, 1, 0);
    assert_eq!(tourn_status(&c, t.id), "finished");

    let to_draw = TournamentPatch { mode: Some("rotating".into()), ..empty_patch() };
    let plan = plan_tournament_update_impl(&c, t.id, &to_draw).unwrap();
    assert_eq!(plan.reset, "roster");
    update_tournament_impl(&c, t.id, to_draw, Some("roster".into())).unwrap();
    assert_eq!(count(&c, "SELECT COUNT(*) FROM teams"), 0);
    assert_eq!(load_players(&c, t.id).unwrap().len(), 8);
    let r1 = start_tournament_impl(&c, t.id).unwrap();
    assert_eq!(r1.len(), 2);
}

#[test]
fn e2e_twenty_two_people_drawn_into_eleven_a_side() {
    // Cena: chegam 22 pessoas sem equipas feitas. Sorteio único, 11v11,
    // marcador livre, uma final. Depois exporta com todos os nomes.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create_tournament_impl(&c, CreateTournamentInput {
        preset_id: "knockout".into(), name: "Taça da Aldeia".into(),
        mode: Some("knockout".into()), target_wins: None, team_size: Some(11),
        scoring: Some(ScoringPatch { mode: Some(ScoreMode::Free), ..Default::default() }),
        extra_config: None,
    }).unwrap();
    for i in 1..=22 { add_player_impl(&c, t.id, format!("Jogador {}", i)).unwrap(); }
    let ms = start_tournament_impl(&c, t.id).unwrap();
    assert_eq!(ms.len(), 1);
    assert_eq!(count(&c, "SELECT COUNT(*) FROM teams"), 2);
    for tw in list_teams_impl(&c, t.id).unwrap() { assert_eq!(tw.members.len(), 11); }
    play(&c, ms[0].id, 1, 4, 2);
    assert_eq!(tourn_status(&c, t.id), "finished");
    let csv = export_tournament_csv_impl(&c, t.id).unwrap();
    for i in 1..=22 { assert!(csv.contains(&format!("Jogador {}", i)), "falta {}", i); }
}

#[test]
fn e2e_remote_and_desktop_see_exactly_the_same_data() {
    // O servidor HTTP chama os mesmos *_impl que o Tauri. Este teste garante
    // que o shape lido por um telemóvel é o mesmo que o do PC.
    let d = db();
    let c = d.conn.lock().unwrap();
    let t = create(&c, "knockout", Some(3), None);
    api_team(&c, t.id, 3, "A");
    api_team(&c, t.id, 3, "B");
    let ms = start_tournament_impl(&c, t.id).unwrap();
    play(&c, ms[0].id, 1, 2, 1);

    let teams = list_teams_impl(&c, t.id).unwrap();
    let matches = list_matches_impl(&c, t.id).unwrap();
    let players = load_players(&c, t.id).unwrap();
    let tournament = get_tournament_impl(&c, t.id).unwrap();

    // Serializar como o routes.rs faz e confirmar que nada se perde.
    let tv = serde_json::to_value(&teams).unwrap();
    assert!(tv[0]["members"].is_array());
    assert_eq!(tv[0]["members"].as_array().unwrap().len(), 3);
    let mv = serde_json::to_value(&matches).unwrap();
    assert!(mv[0].get("bracket_position").is_some());
    assert!(mv[0].get("assigned_at").is_some());
    assert_eq!(mv[0]["score_a"], 2);
    let pv = serde_json::to_value(&players).unwrap();
    assert!(pv[0].get("draws").is_some());
    let ttv = serde_json::to_value(&tournament).unwrap();
    assert!(ttv.get("seed").is_some());
    assert!(ttv.get("config_json").is_some());
}