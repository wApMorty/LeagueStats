//! Propriétés de l'évaluation hors parité (SPEC-64 §4.5, tâche 333) : antisymétrie, indépendance de
//! l'ordre, `WeightedEvaluator` à poids 1, `with_term` à terme nul, lecture des parties de
//! `MasteryTerm::read` sur une base `tempfile`, et critère 4 (un cas modifié échoue avec son
//! chemin JSON).

#![allow(clippy::unwrap_used, clippy::float_cmp)]

use ls_db::Db;
use ls_db::repo::games::{
    AccountRow, GameImpactRow, GameMetricRow, GameRow, RawGame, insert_accounts,
    insert_game_impacts, insert_game_metrics, insert_games,
};
use ls_db::repo::reference::{ChampionRow, insert_champions};
use ls_domain::{ChampionId, Role};
use ls_model::MatchupMatrix;
use ls_model::game_eval::{GameEvaluator, Placed};
use ls_model::mastery::{MasteryTerm, with_term};
use ls_model::matrix::RawPair;
use ls_model::strategy::{Strategy, WeightedEvaluator};
use ls_parity::{cases, check_output};
use serde_json::json;

const AATROX: ChampionId = ChampionId(1);
const AHRI: ChampionId = ChampionId(2);
const ANNIE: ChampionId = ChampionId(3);
const ASHE: ChampionId = ChampionId(4);

fn pair(champion: ChampionId, peer: ChampionId, role: Role, delta2: f64, games: i64) -> RawPair {
    RawPair {
        champion,
        peer,
        role,
        winrate: 50.0 + delta2,
        delta1: 0.0,
        delta2,
        pickrate: 5.0,
        games,
    }
}

/// Matrice synthétique : paires des deux sens, d'un seul sens, et sur des postes différents.
fn matrix() -> MatchupMatrix {
    MatchupMatrix::from_rows(
        vec![
            (AATROX, "Aatrox".into()),
            (AHRI, "Ahri".into()),
            (ANNIE, "Annie".into()),
            (ASHE, "Ashe".into()),
        ],
        vec![],
        vec![
            pair(AATROX, ANNIE, Role::Top, 2.0, 500),
            pair(ANNIE, AATROX, Role::Top, -1.0, 400),
            pair(AHRI, ASHE, Role::Jungle, 1.5, 300),
            pair(AATROX, ASHE, Role::Top, 0.8, 250),
            pair(ANNIE, AHRI, Role::Top, -0.5, 700),
            pair(AATROX, AHRI, Role::Top, 0.4, 900),
        ],
        vec![
            pair(AATROX, AHRI, Role::Top, 1.2, 600),
            pair(AHRI, AATROX, Role::Jungle, 0.6, 650),
            pair(ANNIE, ASHE, Role::Top, 0.9, 300),
        ],
    )
}

fn teams() -> (Vec<Placed>, Vec<Placed>) {
    (
        vec![(AATROX, Some(Role::Top)), (AHRI, Some(Role::Jungle))],
        vec![(ANNIE, Some(Role::Top)), (ASHE, Some(Role::Jungle))],
    )
}

#[test]
fn echanger_les_camps_retourne_le_signe() {
    let evaluator = GameEvaluator::new(&matrix(), 500.0, 500.0);
    let (allies, enemies) = teams();
    let forward = evaluator.team_logit(&allies, &enemies);
    let backward = evaluator.team_logit(&enemies, &allies);
    assert!(forward.abs() > 1e-3, "cas trivial : {forward}");
    assert!((forward + backward).abs() < 1e-12, "{forward} / {backward}");
}

#[test]
fn l_ordre_des_contributions_ne_change_pas_le_total() {
    let evaluator = GameEvaluator::new(&matrix(), 500.0, 500.0);
    let (allies, enemies) = teams();
    let reference = evaluator.team_logit(&allies, &enemies);
    let reversed_allies: Vec<Placed> = allies.iter().rev().copied().collect();
    let reversed_enemies: Vec<Placed> = enemies.iter().rev().copied().collect();
    for (a, e) in [
        (&reversed_allies, &enemies),
        (&allies, &reversed_enemies),
        (&reversed_allies, &reversed_enemies),
    ] {
        assert!((evaluator.team_logit(a, e) - reference).abs() < 1e-12);
    }
}

#[test]
fn poids_a_un_identique_au_bit_pres() {
    let evaluator = GameEvaluator::new(&matrix(), 500.0, 500.0);
    let ones = Strategy {
        name: "Tout".into(),
        force: 1.0,
        duel: 1.0,
        other: 1.0,
        synergy: 1.0,
        mastery: 1.0,
        search: false,
        system: false,
        tree: false,
    };
    assert!(ones.is_calibrated());
    let weighted = WeightedEvaluator::new(&evaluator, &ones);
    let (allies, enemies) = teams();
    assert_eq!(
        weighted.team_logit(&allies, &enemies).to_bits(),
        evaluator.team_logit(&allies, &enemies).to_bits()
    );
    for (index, &champion) in allies.iter().enumerate() {
        assert_eq!(
            weighted
                .contribution(champion, &allies[..index], &enemies)
                .to_bits(),
            evaluator
                .contribution(champion, &allies[..index], &enemies)
                .to_bits()
        );
    }
}

#[test]
fn terme_nul_laisse_la_probabilite_inchangee() {
    for p in [0.0, 1e-9, 0.2, 0.5, 0.73, 1.0] {
        assert_eq!(with_term(p, 0.0).to_bits(), p.to_bits());
        assert_eq!(with_term(p, -0.0).to_bits(), p.to_bits());
    }
    assert!(with_term(0.5, 1.0) > 0.5);
}

/// Parties de `puuid-a` : Aatrox (+3 points) et Ahri (−2) en `SoloQ` ; une partie de `puuid-b` en
/// file 450 (écartée) ; un impact d'un autre participant, ignoré.
#[allow(clippy::too_many_lines)]
async fn seeded_db(path: &std::path::Path) -> Db {
    let db = Db::open(path).await.unwrap();
    let mut tx = db.begin().await.unwrap();
    let champion = |id: i64, name: &str| ChampionRow {
        id,
        slug: name.to_lowercase(),
        name: name.into(),
        title: None,
    };
    insert_champions(&mut tx, &[champion(1, "Aatrox"), champion(2, "Ahri")])
        .await
        .unwrap();
    insert_accounts(
        &mut tx,
        &[
            AccountRow {
                id: 1,
                puuid: "puuid-a".into(),
            },
            AccountRow {
                id: 2,
                puuid: "puuid-b".into(),
            },
        ],
    )
    .await
    .unwrap();
    let game = |id: i64, account_id: i64, queue_id: i64, created_ms: i64, participant: i64| {
        (
            GameRow {
                id,
                account_id,
                queue_id,
                created_ms,
                duration_s: None,
                participant_id: Some(participant),
                captured_ms: created_ms,
            },
            RawGame {
                game: "{}".into(),
                timeline: None,
                eog: None,
            },
        )
    };
    insert_games(
        &mut tx,
        &[
            game(12, 1, 420, 200, 2),
            game(11, 1, 420, 100, 1),
            game(13, 2, 450, 300, 1),
        ],
    )
    .await
    .unwrap();
    let metric =
        |game_id: i64, participant_id: i64, is_player: bool, champion_id: i64| GameMetricRow {
            game_id,
            participant_id,
            metric: "kda".into(),
            is_player,
            role: None,
            champion_id: Some(champion_id),
            value: 1.0,
            norm_mean: None,
            norm_sd: None,
            norm_n: None,
            z_norm: None,
            objective_value: None,
            objective_sd: None,
            objective_source: None,
            z_objective: None,
            grid_version: None,
        };
    insert_game_metrics(
        &mut tx,
        &[
            metric(11, 1, true, 1),
            metric(11, 2, false, 2),
            metric(12, 2, true, 2),
            metric(13, 1, true, 1),
        ],
    )
    .await
    .unwrap();
    let impact = |game_id: i64, participant_id: i64, event_ms: i64, delta_p: f64| GameImpactRow {
        game_id,
        participant_id,
        event_ms,
        event_type: "kill".into(),
        delta_p,
        model_version: "v".into(),
    };
    insert_game_impacts(
        &mut tx,
        &[
            impact(11, 1, 10, 0.01),
            impact(11, 1, 20, 0.02),
            impact(11, 2, 30, 0.5),
            impact(12, 2, 10, -0.02),
            impact(13, 1, 10, 0.1),
        ],
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    db
}

#[tokio::test]
async fn maitrise_lue_dans_la_base() {
    let dir = tempfile::tempdir().unwrap();
    let db = seeded_db(&dir.path().join("lsc.db")).await;

    // Tous les comptes : deux parties SoloQ, la partie en file 450 est écartée.
    // Référence (3 − 2) / 2 = 0,5 ; Aatrox +2,5 sur une partie, Ahri −2,5.
    let term = MasteryTerm::read(&db, None).await.unwrap();
    assert_eq!((term.games("aatrox"), term.games("Ahri")), (1, 1));
    let expected = 0.0717 * 2.5 / (1.0 + 42.4);
    assert!((term.logit("Aatrox") - expected).abs() < 1e-9);
    assert!((term.logit("AHRI") + expected).abs() < 1e-9);
    assert_eq!(term.logit("Inconnu"), 0.0);

    // Compte b : sa seule partie est en file 450. Compte inconnu : aucune partie.
    for puuid in ["puuid-b", "puuid-inconnu"] {
        let term = MasteryTerm::read(&db, Some(puuid)).await.unwrap();
        assert_eq!(term.games("Aatrox"), 0, "{puuid}");
    }
    let term = MasteryTerm::read(&db, Some("puuid-a")).await.unwrap();
    assert_eq!(term.games("Aatrox"), 1);
}

#[test]
fn un_cas_modifie_echoue_avec_le_chemin_json() {
    let mut case = cases("game_eval").remove(0);
    let actual = case.output.clone();
    assert!(check_output(&case, &actual).is_ok());
    case.output["team_logit"] = json!(case.output["team_logit"].as_f64().unwrap() + 1.0);
    let Err(message) = check_output(&case, &actual) else {
        panic!("un output modifié doit échouer");
    };
    assert!(
        message.starts_with("$.output.team_logit"),
        "message inattendu : {message}"
    );
}
