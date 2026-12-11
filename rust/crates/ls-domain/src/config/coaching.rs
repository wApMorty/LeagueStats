//! Réglages du coach de gameplay (`coaching_config` du Python, `src/config_coaching.py`) lus par le
//! code porté. Même nom, même valeur ; l'origine est rappelée en tête de chaque commentaire.

use crate::Role;

/// (`CoachingConfig.ROLE_BOUND_ITEMS`) Poste de chaque joueur quand l'écran de fin manque
/// (rattrapage) : `roleBoundItem`, l'objet de quête de rôle. Relevé le 2026-09-29 sur les 24
/// premières parties capturées : 60 sur 60 conformes à `detectedTeamPosition` là où l'écran de fin
/// existe. Tout autre objet non nul est une paire de bottes, soit la quête du tireur.
pub const ROLE_BOUND_ITEMS: [(i64, Role); 6] = [
    (1220, Role::Top),
    (1221, Role::Top),
    (1209, Role::Jungle),
    (1206, Role::Middle),
    (1208, Role::Support),
    (2055, Role::Support),
];

/// (`CoachingConfig.SMITE_SPELL_ID`) Identifiant du sort Châtiment : il désigne la jungle.
pub const SMITE_SPELL_ID: i64 = 11;

/// (`CoachingConfig.MIN_TREND_SAMPLE`) Parties par moitié de fenêtre comparée.
pub const MIN_TREND_SAMPLE: usize = 5;
