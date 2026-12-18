//! Propriétés du cœur hors parité (SPEC-64 §4.5, tâche 332) : bornes du shrink, scores sans nom ou
//! sans équipe, propriété du terme de risque, Brier et garde-fou sur base vide.

#![allow(clippy::unwrap_used, clippy::float_cmp)]

use ls_db::Db;
use ls_domain::config::analysis::{DEFAULT_K_MATCHUP, SHRINK_K_MAX, SHRINK_K_MIN};
use ls_domain::{ChampionId, Role};
use ls_model::MatchupMatrix;
use ls_model::aggregate::PairStats;
use ls_model::calibration::brier_score;
use ls_model::lane_restante::is_enabled;
use ls_model::lookahead::worst_case_term;
use ls_model::matrix::RawPair;
use ls_model::scoring::{
    ChampionScorer, ScoreContext, delta2_to_win_advantage, filter_valid_matchups,
};
use ls_model::shrink::{Sample, estimate_shrink_k};

const A: ChampionId = ChampionId(1);
const B: ChampionId = ChampionId(2);

fn pair(peer: ChampionId, delta2: f64, games: i64) -> PairStats {
    PairStats {
        peer,
        winrate: 50.0 + delta2,
        delta1: 0.0,
        delta2,
        pickrate: 5.0,
        games,
    }
}

fn empty_matrix() -> MatchupMatrix {
    MatchupMatrix::from_rows(
        vec![(A, "Aatrox".into()), (B, "Ahri".into())],
        vec![],
        vec![RawPair {
            champion: A,
            peer: B,
            role: Role::Top,
            winrate: 52.0,
            delta1: 0.0,
            delta2: 2.0,
            pickrate: 5.0,
            games: 500,
        }],
        vec![],
    )
}

#[test]
fn bissection_sans_signal_rend_none() {
    // delta2 nul : la dispersion ne dépasse pas le bruit, aucun K mesurable.
    let samples: Vec<Sample> = vec![(0.0, 50.0, 1000), (0.0, 52.0, 500)];
    assert_eq!(estimate_shrink_k(&samples), None);
}

#[test]
fn k_borne_basse_et_haute() {
    // Signal fort (variance bornée à 100) : K brut ~25, ramené à SHRINK_K_MIN.
    assert_eq!(estimate_shrink_k(&[(60.0, 50.0, 1)]), Some(SHRINK_K_MIN));
    // Signal quasi nul mais positif : K brut énorme, ramené à SHRINK_K_MAX.
    let tiny = (2500.0_f64 + 1e-4).sqrt();
    assert_eq!(estimate_shrink_k(&[(tiny, 50.0, 1)]), Some(SHRINK_K_MAX));
}

#[test]
fn score_sans_nom_de_champion_vaut_zero() {
    let matrix = empty_matrix();
    let scorer = ChampionScorer::new(&matrix, false);
    let matchups = matrix.matchups_of(A, None);
    let ctx = ScoreContext {
        champion: None,
        team: &[B],
        ..ScoreContext::default()
    };
    assert_eq!(scorer.score_against_team(&matchups, &ctx), 0.0);
}

#[test]
fn equipe_vide_donne_le_blind_pur() {
    let matrix = empty_matrix();
    let scorer = ChampionScorer::new(&matrix, false);
    let matchups = matrix.matchups_of(A, None);
    let ctx = ScoreContext {
        champion: Some(A),
        ..ScoreContext::default()
    };
    let avg = scorer.avg_delta2(&matchups);
    let expected =
        (ls_model::stats::sigmoid(delta2_to_win_advantage(avg, DEFAULT_K_MATCHUP)) - 0.5) * 100.0;
    let got = scorer.score_against_team(&matchups, &ctx);
    assert!((got - expected).abs() < 1e-12, "{got} != {expected}");
}

#[test]
fn terme_de_risque_ne_peut_qu_abaisser_la_moyenne() {
    // Propriété : la moyenne des pires delta2 ne dépasse jamais la moyenne du pool plausible.
    let pools = [
        vec![pair(B, 3.0, 300), pair(A, -2.0, 200), pair(B, 1.0, 400)],
        vec![pair(B, 0.5, 100), pair(A, 0.5, 100)],
        vec![pair(B, -4.0, 500), pair(A, 4.0, 500), pair(B, 2.0, 90)],
    ];
    for pool in &pools {
        let matrix = empty_matrix();
        let scorer = ChampionScorer::new(&matrix, false);
        let (worst, weight) = worst_case_term(pool, 2);
        let avg = scorer.avg_delta2(&filter_valid_matchups(pool));
        assert!(worst <= avg + 1e-12, "pire {worst} > moyenne {avg}");
        assert_eq!(weight, 1.0);
    }
    assert_eq!(worst_case_term(&[pair(B, 3.0, 1)], 3), (0.0, 0.0));
}

#[test]
fn brier_sur_cas_connus() {
    assert_eq!(brier_score(&[(0.5, 1), (0.5, 0)]), Some(0.25));
    assert_eq!(brier_score(&[(1.0, 0), (0.0, 1)]), Some(1.0));
}

#[tokio::test]
async fn garde_fou_ferme_sur_base_vide() {
    let db = Db::open_in_memory().await.unwrap();
    assert!(!is_enabled(&db, "spec43-v1").await.unwrap());
}
