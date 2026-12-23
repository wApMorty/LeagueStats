//! Réglages du moteur de draft (`draft_config` du Python, `src/config_constants.py`) lus par le code
//! porté. Même nom, même valeur ; l'origine est rappelée en tête de chaque commentaire.
//!
//! Les constantes de `role_inference_config` (`EPSILON`…) restent dans [`super::analysis`].

/// (`phases.py`, `is_draft_complete`) Picks verrouillés qui terminent la draft : 5 par équipe.
pub const DRAFT_PICKS_TOTAL: usize = 10;

/// (`phases.py`, `is_ban_phase`) Bans de la draft standard, 5 par équipe : au-delà, la phase de bans
/// est finie.
pub const DRAFT_BANS_TOTAL: usize = 10;

/// (`draft_config.MIN_CHAMPION_GAMES`) Sous ce total de parties (tous les matchups d'un candidat),
/// l'échantillon est trop mince pour classer : le champion est écarté et affiché à part.
pub const MIN_CHAMPION_GAMES: i64 = 200;

/// (`draft_config.SEARCH_TOP_N`) Candidats de la réponse du vis-à-vis non vu : les N champions les
/// plus joués de la lane (SPEC-48 §1.3).
pub const SEARCH_TOP_N: usize = 8;

/// (`draft_config.DEFAULT_SYNERGY_WEIGHT`) Mélange matchup/synergie du `DraftScorer` : 0 = matchups
/// seuls, 1 = synergies seules.
pub const DEFAULT_SYNERGY_WEIGHT: f64 = 0.5;

/// (SPEC-65 §2, critère 5) Plafond du 90e centile de `recommend`, en ms, sur le corpus de la sonde
/// `draft_recommend` : le bench `ls-draft/tests/bench.rs` échoue au-delà.
pub const DRAFT_RECOMMEND_P90_MS: f64 = 200.0;

/// (`ban_advice._PRECALCULATED_LIMIT`) Bans lus dans le cache `pool_bans` avant filtrage des
/// indisponibles : assez pour qu'il en reste 3 même après les bans alliés et ennemis.
pub const PRECALCULATED_BANS_LIMIT: usize = 15;

/// (`draft_config.GRIMOIRE_BAN_ROWS`) Menaces lues pour annoter le grimoire : un gain par champion
/// menaçant, au-delà des bans affichés.
pub const GRIMOIRE_BAN_ROWS: usize = 250;

/// (`draft_config.DUEL_ARROW_THRESHOLDS`) Paliers du duel direct, en points de winrate : un chevron
/// par palier franchi (SPEC-14 §2.2).
pub const DUEL_ARROW_THRESHOLDS: [f64; 3] = [1.0, 2.0, 3.0];

/// (`draft_config.OUTCOME_MATCH_WINDOW_HOURS`) Fenêtre maximale, en heures, entre la fin de la draft
/// et le début de la partie correspondante dans l'historique.
pub const OUTCOME_MATCH_WINDOW_HOURS: f64 = 6.0;

/// (`draft_config.OUTCOME_MIN_ALLY_OVERLAP`) Champions communs exigés (sur 5) entre une prédiction et
/// une partie, des deux côtés.
pub const OUTCOME_MIN_ALLY_OVERLAP: usize = 4;

/// (`analysis_config.MODEL_VERSION`) Version du modèle journalisée avec chaque prédiction, sans calibration appliquée (`Calibration`).
pub const DEFAULT_MODEL_VERSION: &str = "spec43-v1";

/// (`analysis_config.AUTO_CALIBRATION_CHECK_INTERVAL`) Prédictions labellisées entre deux
/// diagnostics automatiques de calibration, au-delà de `MIN_ROWS_FOR_CALIBRATION`.
pub const AUTO_CALIBRATION_CHECK_INTERVAL: i64 = 20;

/// (`analysis_config.CALIBRATION_APPLY_MIN_ROWS`) Parties minimales avant de proposer un réglage.
pub const CALIBRATION_APPLY_MIN_ROWS: usize = 100;

/// (`analysis_config.CALIBRATION_CI_CONFIDENCE`) Niveau de l'intervalle bootstrap du facteur
/// d'échelle.
pub const CALIBRATION_CI_CONFIDENCE: f64 = 0.90;

/// (`analysis_config.CALIBRATION_CI_RESAMPLES`) Rééchantillons de l'intervalle bootstrap.
pub const CALIBRATION_CI_RESAMPLES: usize = 200;

/// (`calibration.scale_interval`, paramètre `seed`) Graine de l'intervalle : deux affichages du
/// même diagnostic donnent le même intervalle.
pub const CALIBRATION_CI_SEED: u64 = 0;

/// (`draft_config.SNAPSHOT_BAN_COUNT`) Bans conseillés que l'instantané de draft porte.
pub const SNAPSHOT_BAN_COUNT: usize = 4;

/// (`draft_config.GRIMOIRE_ROLE_SHARE`) Part minimale, en %, d'un poste pour qu'un champion y figure
/// dans le grimoire.
pub const GRIMOIRE_ROLE_SHARE: f64 = 5.0;

/// (`draft_config.SWAP_MIN_GAIN_PTS`) Gain minimal, en points de victoire prédite, pour conseiller
/// un échange de rôle.
pub const SWAP_MIN_GAIN_PTS: f64 = 1.0;

/// Gain d'équipe minimal, en points de dispersion des matrices de postes, pour conseiller un échange de
/// place. Au-dessus, le gain garde son signe sur les scrapes des 7 et 25 novembre et du 18 décembre 2026.
pub const PICK_SWAP_MIN_GAIN: f64 = 0.10;

/// (`game_plan_config.DUEL_GAP_MINUTES`) Minutes des écarts du duel `OneTricks` affichés.
pub const DUEL_GAP_MINUTES: [usize; 3] = [5, 10, 15];

/// (`game_plan_config.DUEL_SOLO_KILL_MINUTES`) Solo kills et morts comptés avant cette minute.
pub const DUEL_SOLO_KILL_MINUTES: usize = 6;

/// (`game_plan_config.DUEL_Z`) Coefficient de l'intervalle à 95 % des écarts moyens du duel.
pub const DUEL_Z: f64 = 1.96;

/// (`game_plan_config.DUEL_DURATION_LABELS`) Tranches de durée de `wF`/`lF` : moins de libellés que
/// de tranches, les tranches en trop s'additionnent à la dernière.
pub const DUEL_DURATION_LABELS: [&str; 6] = ["< 15", "15-20", "20-25", "25-30", "30-35", "35+"];

/// Palier des pages de build `LoLalytics`, indépendant de celui des données de draft. Étude du
/// 2026-12-19 : un peu plus proche d'`OneTricks` que Diamant+ (`docs/adr/ADR-006`).
pub const LOADOUT_TIER: &str = "master_plus";

/// Période de ces pages, en jours : 30 au lieu de 14, pour garder assez de parties par duel.
pub const LOADOUT_WINDOW: &str = "30";

/// (`draft_config.LOADOUT_MATCHUP_ALPHA`) Risque du test binomial qui décide si le duel change un
/// composant de la build générale (SPEC-15 §3.2.1).
pub const LOADOUT_MATCHUP_ALPHA: f64 = 0.05;

/// Repli `LoLalytics` : une option n'en remplace une autre que si elle est jouée au duel au moins une
/// fois sur ce nombre de fois où l'autre l'est. Sur des milliers de parties, la hausse significative
/// seule retient des options à moins de 5 %. Étude du 2026-12-19, 54 duels : un tiers et un quart
/// donnent les mêmes changements à un près (`specs/build-repli-lolalytics/spec.md`).
pub const LOADOUT_MIN_RATIO_TO_CURRENT: i64 = 3;

/// (`draft_config.LOADOUT_SITUATIONAL_ITEMS`) Plafond du bloc « Situationnels » : suites du core,
/// hors départ, core, bottes et composants déjà listés (SPEC-31).
pub const LOADOUT_SITUATIONAL_ITEMS: usize = 8;

/// (`draft_config.LOADOUT_PATH_MIN_SHARE`) Part minimale des parties du core pour qu'une suite du core
/// soit gardée (SPEC-31 §1).
pub const LOADOUT_PATH_MIN_SHARE: f64 = 0.05;

/// (`draft_config.LOADOUT_PATH_MIN_GAMES`) Parties minimales d'une suite du core, en plus de
/// [`LOADOUT_PATH_MIN_SHARE`].
pub const LOADOUT_PATH_MIN_GAMES: i64 = 3;

/// (`draft_config.LOADOUT_ITEM_SETS`) Sets d'objets écrits dans le client : les builds les plus
/// jouées (SPEC-60 §4.4).
pub const LOADOUT_ITEM_SETS: usize = 3;

/// (`draft_config.LOADOUT_BUILD_MIN_DUEL_GAMES`) Parties de duel minimales pour qu'un onglet du duel
/// entre dans le classement des sets (SPEC-60 §4.4).
pub const LOADOUT_BUILD_MIN_DUEL_GAMES: i64 = 3;

/// (`draft_config.LOADOUT_RUNE_PAGES`) Pages de runes proposées au choix dans la draft (SPEC-38).
pub const LOADOUT_RUNE_PAGES: usize = 3;

/// (`draft_config.LOADOUT_PREFIX`) Préfixe de la page de runes et des sets d'objets écrits par le coach :
/// seuls les éléments qui le portent sont supprimés ou remplacés.
pub const LOADOUT_PREFIX: &str = "LS ";

/// (`draft_config.LOADOUT_TIMEOUT_SECONDS`) Délai d'une page `OneTricks` pendant la draft, une seule
/// tentative.
pub const LOADOUT_TIMEOUT_S: f64 = 5.0;

/// (`draft_config.LOADOUT_USER_AGENT`) User-Agent des pages `OneTricks`. Avec le User-Agent par défaut
/// d'un client HTTP, `OneTricks` répond 429 (contrôle anti-bot).
pub const LOADOUT_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/128.0 Safari/537.36";

/// (`draft_config.REALITY_STABLE_S`) Temps de jeu pendant lequel les postes relevés en partie restent
/// identiques avant d'être pris en compte (SPEC-27 §4.1).
pub const REALITY_STABLE_S: f64 = 10.0;

/// (`draft_config.REALITY_MAX_CORRECTIONS`) Recalculs du face-à-face au plus par partie.
pub const REALITY_MAX_CORRECTIONS: u32 = 3;

/// (`draft_config.OUTCOME_BACKFILL_LIMIT`) Prédictions en attente examinées à chaque rapprochement.
pub const OUTCOME_BACKFILL_LIMIT: i64 = 20;

/// (`draft_config.OUTCOME_HISTORY_DEPTH`) Parties de l'historique lues à chaque rapprochement.
pub const OUTCOME_HISTORY_DEPTH: u32 = 10;
