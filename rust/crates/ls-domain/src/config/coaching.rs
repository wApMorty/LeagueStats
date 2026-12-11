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

/// (`CoachingConfig.EARLY_MINUTE`) Instants fixes, en minutes. Écarts d'or et d'XP pris à 15 min
/// comme `gd15`/`exp15` d'`OneTricks`, pour que l'objectif soit comparable.
pub const EARLY_MINUTE: usize = 10;

/// (`CoachingConfig.LANE_MINUTE`) Image de la fin de la phase de lane, en minutes.
pub const LANE_MINUTE: usize = 14;

/// (`CoachingConfig.DIFF_MINUTE`) Image des écarts d'or et d'XP face à l'adversaire direct.
pub const DIFF_MINUTE: usize = 15;

/// (`CoachingConfig.MONEYBALL_TRADE_WINDOW_S`) Mort « sans contrepartie » : aucun kill ni objectif
/// de son équipe à ± cette durée, en secondes. Validé par @pj35 le 2026-10-20.
pub const MONEYBALL_TRADE_WINDOW_S: f64 = 20.0;

/// (`CoachingConfig.GRID_VERSION`) Incrémenté à chaque changement de grille ou de métriques : les
/// analyses d'une autre version sont recalculées au démarrage (SPEC-19 §8). SPEC-36 : métrique
/// `untraded_deaths_14` ; SPEC-57 : norme lue sur les lobbys du même compte.
pub const GRID_VERSION: i64 = 3;

/// (`CoachingConfig.NORM_WINDOW_GAMES`) La norme se lit sur les parties les plus récentes, pour
/// suivre le niveau.
pub const NORM_WINDOW_GAMES: i64 = 50;

/// (`CoachingConfig.MIN_NORM_SAMPLE`) Sous cette taille d'échantillon, un Z de norme est stocké
/// mais jamais affiché.
pub const MIN_NORM_SAMPLE: usize = 15;

/// (`CoachingConfig.MIN_OBJECTIVE_SAMPLE`) Sous cette taille d'échantillon, l'objectif `OneTricks`
/// d'une métrique est écarté.
pub const MIN_OBJECTIVE_SAMPLE: usize = 20;

/// (`CoachingConfig.MIN_ABS_Z`) Écart minimal (en Z) d'un constat.
pub const MIN_ABS_Z: f64 = 1.0;

/// (`CoachingConfig.TOP_NEGATIVE`) Constats négatifs retenus par partie.
pub const TOP_NEGATIVE: usize = 3;

/// (`CoachingConfig.TOP_POSITIVE`) Constats positifs retenus par partie.
pub const TOP_POSITIVE: usize = 2;

/// (`grid.GRID`) Poids de chaque métrique par poste : 2 = métrique principale, 1 = secondaire.
/// Grille de SPEC-19 §5.1, révisée par l'exploration du 2026-09-29 (24 parties, spec §5.3) :
/// d < 0,3 fait perdre un rang, un d de mauvais signe retire la métrique, d >= 1 fait monter à 2,
/// d >= 0,9 ajoute une métrique absente au rang 1.
pub const GRID: [(Role, &[(&str, i64)]); 5] = [
    (
        Role::Top,
        &[
            ("cs_10", 1),
            ("gold_diff_15", 2),
            ("xp_diff_15", 2),
            ("deaths_before_14", 2),
            ("solo_deaths", 2),
            ("deaths_per_10", 2),
            ("untraded_deaths_14", 2),
            ("damage_per_min", 1),
            ("structure_damage_per_min", 2),
        ],
    ),
    (
        Role::Jungle,
        &[
            ("cs_10", 1),
            ("cs_per_min", 1),
            ("gold_diff_15", 1),
            ("xp_diff_15", 1),
            ("deaths_before_14", 1),
            ("solo_deaths", 1),
            ("deaths_per_10", 2),
            ("untraded_deaths_14", 2),
            ("kill_participation", 1),
            ("objective_presence", 1),
            ("structure_damage_per_min", 1),
        ],
    ),
    (
        Role::Middle,
        &[
            ("cs_10", 1),
            ("cs_per_min", 1),
            ("gold_diff_15", 2),
            ("xp_diff_15", 2),
            ("deaths_before_14", 1),
            ("solo_deaths", 1),
            ("deaths_per_10", 2),
            ("untraded_deaths_14", 2),
            ("kill_participation", 1),
            ("damage_per_min", 2),
            ("damage_share", 2),
            ("structure_damage_per_min", 1),
        ],
    ),
    (
        Role::Bottom,
        &[
            ("cs_10", 1),
            ("cs_14", 2),
            ("cs_per_min", 2),
            ("gold_diff_15", 2),
            ("xp_diff_15", 2),
            ("deaths_before_14", 2),
            ("solo_deaths", 2),
            ("deaths_per_10", 2),
            ("untraded_deaths_14", 2),
            ("objective_presence", 1),
            ("damage_per_min", 2),
            ("damage_share", 2),
            ("structure_damage_per_min", 2),
        ],
    ),
    (
        Role::Support,
        &[
            ("gold_diff_15", 1),
            ("xp_diff_15", 1),
            ("deaths_before_14", 1),
            ("deaths_per_10", 2),
            ("untraded_deaths_14", 2),
            ("kill_participation", 1),
            ("objective_presence", 1),
            ("vision_per_min", 2),
            ("wards_killed_per_10", 1),
            ("control_wards_per_10", 2),
            ("structure_damage_per_min", 1),
        ],
    ),
];
