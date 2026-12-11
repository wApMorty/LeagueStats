//! `MatchupMatrix` sur des lignes synthétiques : filtres et agrégation des accesseurs (miroir des
//! requêtes Python), matrice vide, chargement depuis une base en mémoire.

#![allow(clippy::unwrap_used, clippy::float_cmp)]

use ls_db::Db;
use ls_db::repo::reference::{
    ChampionRoleRow, ChampionRow, MatchupRow, insert_champion_roles, insert_champions,
    insert_matchups,
};
use ls_domain::{ChampionId, Role};
use ls_model::MatchupMatrix;
use ls_model::matrix::RawPair;

const A: ChampionId = ChampionId(1);
const B: ChampionId = ChampionId(2);
const C: ChampionId = ChampionId(3);

fn row(
    champion: ChampionId,
    peer: ChampionId,
    role: Role,
    delta2: f64,
    pickrate: f64,
    games: i64,
) -> RawPair {
    RawPair {
        champion,
        peer,
        role,
        winrate: 50.0 + delta2,
        delta1: delta2 / 2.0,
        delta2,
        pickrate,
        games,
    }
}

fn matrix() -> MatchupMatrix {
    MatchupMatrix::from_rows(
        vec![
            (A, "Aatrox".into()),
            (B, "Kai'Sa".into()),
            (C, "Teemo".into()),
        ],
        vec![(A, Role::Top, 90.0), (A, Role::Middle, 10.0)],
        vec![
            // A contre B sur deux postes : agrégés.
            row(A, B, Role::Middle, 4.0, 30.0, 300),
            row(A, B, Role::Top, 1.0, 80.0, 100),
            // A contre C : pickrate au seuil exact (0,5) et peu de parties.
            row(A, C, Role::Top, -2.0, 0.5, 50),
            // C contre A : ligne à 0 partie.
            row(C, A, Role::Top, 3.0, 2.0, 0),
            row(C, A, Role::Jungle, 5.0, 2.0, 0),
        ],
        vec![row(A, B, Role::Top, 2.0, 1.0, 500)],
    )
}

#[test]
fn matrice_vide() {
    let m = MatchupMatrix::default();
    assert!(m.matchups_of(A, None).is_empty());
    assert_eq!(m.delta2(A, B, None), None);
    assert!(m.pair_table(None).is_empty());
    assert!(m.lane_winrates(None).is_empty());
    assert!(m.lane_distributions().is_empty());
    assert_eq!(m.id_of("Aatrox"), None);
}

#[test]
fn champion_sans_ligne() {
    let m = matrix();
    assert!(m.matchups_of(B, None).is_empty());
    assert!(m.synergies_of(C, None).is_empty());
    assert!(
        m.reverse_matchups_for_draft(B, Some(Role::Jungle))
            .is_empty()
    );
}

#[test]
fn agregation_multi_poste_ponderee_par_les_parties() {
    let m = matrix();
    let all = m.matchups_of(A, None);
    // `pickrate > 0,5` strict : C (au seuil) est écarté.
    assert_eq!(all.len(), 1);
    let ab = &all[0];
    assert_eq!(ab.peer, B);
    assert_eq!(ab.games, 400);
    assert_eq!(ab.delta2, (4.0 * 300.0 + 1.0 * 100.0) / 400.0);
    // Somme des pickrates bornée à 100.
    assert_eq!(ab.pickrate, 100.0);
    // Filtre de poste.
    let top = m.matchups_of(A, Some(Role::Top));
    assert_eq!(top[0].delta2, 1.0);
    let draft = m.matchups_for_draft(A, None);
    assert_eq!((draft[0].winrate, draft[0].delta1), (50.0, 0.0));
}

#[test]
fn zero_partie_donne_la_moyenne_simple() {
    let m = matrix();
    let rows = m.matchups_of(C, None);
    assert_eq!(rows[0].games, 0);
    assert_eq!(rows[0].delta2, 4.0);
}

#[test]
fn seuils_larges_des_lectures_bulk_et_ponctuelles() {
    let m = matrix();
    // `pickrate >= 0,5` mais `games >= 80` : A contre C (50 parties) reste écarté.
    assert_eq!(m.delta2(A, C, None), None);
    assert_eq!(m.delta2(A, B, Some(Role::Middle)), Some(4.0));
    let table = m.pair_table(None);
    assert_eq!(table.len(), 1);
    assert_eq!(table[&(A, B)], ((4.0 * 300.0 + 100.0) / 400.0, 400));
    let reverse = m.reverse_matchups_for_draft(B, None);
    assert_eq!(reverse.len(), 1);
    assert_eq!(reverse[0].peer, A);
    // Synergie : 500 parties ≥ 200, pickrate 1 ≥ 0,5.
    assert_eq!(m.synergy_pair_table(Some(Role::Top))[&(A, B)], (2.0, 500));
    assert!(m.synergy_pair_table(Some(Role::Middle)).is_empty());
}

#[test]
fn winrates_de_lane_et_parts_de_postes() {
    let m = matrix();
    let top = m.lane_winrates(Some(Role::Top));
    // C n'a que des lignes à 0 partie : écarté (`HAVING SUM(games) > 0`).
    assert_eq!(top.len(), 1);
    assert_eq!(top[0].0, A);
    assert_eq!(top[0].2, 150);
    assert_eq!(top[0].1, (51.0 * 100.0 + 48.0 * 50.0) / 150.0);
    let parts = m.lane_distributions();
    assert_eq!(parts[&A][&Role::Top], 90.0);
    // C absent de `champion_roles` et sans partie : absent du repli.
    assert!(!parts.contains_key(&C));
}

#[test]
fn nom_et_identifiant_casse_ignoree() {
    let m = matrix();
    assert_eq!(m.id_of("kai'sa"), Some(B));
    assert_eq!(m.id_of("TEEMO"), Some(C));
    assert_eq!(m.name(A), Some("Aatrox"));
    assert_eq!(
        m.champions().map(|(id, _)| id).collect::<Vec<_>>(),
        vec![A, B, C]
    );
}

#[tokio::test]
async fn chargement_depuis_la_base_et_repli_des_parts() {
    let db = Db::open_in_memory().await.unwrap();
    let mut tx = db.begin().await.unwrap();
    let champions =
        [(1, "aatrox", "Aatrox"), (2, "kaisa", "Kai'Sa")].map(|(id, slug, name)| ChampionRow {
            id,
            slug: slug.into(),
            name: name.into(),
            title: None,
        });
    insert_champions(&mut tx, &champions).await.unwrap();
    insert_champion_roles(
        &mut tx,
        &[ChampionRoleRow {
            champion_id: 2,
            role: "bottom".into(),
            share: 100.0,
        }],
    )
    .await
    .unwrap();
    let matchup = |role: &str, games| MatchupRow {
        champion_id: 1,
        enemy_id: 2,
        role: role.into(),
        winrate: 52.0,
        delta1: 0.0,
        delta2: 1.5,
        pickrate: 3.0,
        games,
    };
    insert_matchups(&mut tx, &[matchup("top", 300), matchup("middle", 100)])
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let m = MatchupMatrix::load(&db).await.unwrap();
    assert_eq!(m.raw_matchups().len(), 2);
    // Ordre des postes de `Role::ALL`, pas l'ordre alphabétique de la clé SQL.
    assert_eq!(m.raw_matchups()[0].role, Role::Top);
    assert_eq!(m.delta2(A, B, None), Some(1.5));
    let parts = m.lane_distributions();
    // A n'a pas de part déclarée : repli sur le volume de ses matchups, ramené à 100.
    assert_eq!(parts[&A][&Role::Top], 75.0);
    assert_eq!(parts[&A][&Role::Middle], 25.0);
    assert_eq!(parts[&B][&Role::Bottom], 100.0);
}
