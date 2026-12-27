//! Régressions de la draft. Hermétique : pages `OneTricks` réduites de Yorick top, relevées le
//! 2026-12-22 (`fixtures/onetricks_yorick.json`), sans aucune partie ni joueur.

#![allow(clippy::unwrap_used)]

use ls_draft::loadout::build::{Build, Substitution, adapt_to_matchup, pick_build};
use serde_json::Value;

/// La build générale de Yorick, puis celle de son duel contre `opponent`.
fn yorick(opponent: &str) -> (Build, Build, Vec<Substitution>) {
    let pages: Value =
        serde_json::from_str(include_str!("fixtures/onetricks_yorick.json")).unwrap();
    let general = pick_build(&pages["general"]).unwrap();
    let (build, substitutions) = adapt_to_matchup(&pages["general"], &pages[opponent]).unwrap();
    (general, build, substitutions)
}

/// Régression 2026-12-22 : les 4 pages publiées contre Garen couvrent 6 des 23 parties en Conqueror.
/// Triumph et Legend: Alacrity (3 parties observées) étaient testées comme si elles en avaient 11 sur
/// 23, et composaient une page que personne ne publie.
#[test]
fn rune_mineure_testee_sur_les_parties_publiees() {
    let (general, build, substitutions) = yorick("garen");
    assert_eq!(substitutions, []);
    assert_eq!(build.perks, general.perks);
}

/// Contre-épreuve : contre Sion, Legend: Haste reste significative sur les seules parties publiées
/// (4 sur 6, contre 20 % en général).
#[test]
fn rune_mineure_nette_du_duel_gardee() {
    let (_, build, substitutions) = yorick("sion");
    let changes: Vec<_> = substitutions
        .iter()
        .map(|sub| (sub.category.as_str(), sub.new.as_slice(), sub.duel_games))
        .collect();
    assert_eq!(changes, [("Rune 2", &[9105][..], 6)]);
    assert!(build.perks.contains(&9105));
}

/// Régression 2026-12-27 : une option que le duel sur-représente remplace celle de la page générale, même
/// minoritaire au duel. Contre Ekko, Arcane Comet (20 % du duel, 4 % en général) restait derrière Grasp et
/// Conqueror : la part au duel ne décide pas, seul compte l'écart au général.
#[test]
fn option_sur_representee_remplace_meme_minoritaire() {
    let (general, build, substitutions) = yorick("ekko");
    let changes: Vec<_> = substitutions
        .iter()
        .map(|sub| (sub.category.as_str(), sub.new.as_slice()))
        .collect();
    assert_eq!(changes, [("Keystone", &[8229][..])]);
    assert!(general.perks.contains(&8010));
    assert!(build.perks.contains(&8229) && !build.perks.contains(&8010));
}
