//! Vues des écrans Rang, Progression et Calibration (`rank_view`, `progression_view` et `calibration_view`
//! de `src/client/data.py`) : les clés des dictionnaires du Python sont les noms des champs. Les `SVG` sont
//! des chaînes prêtes à poser.

use serde::{Deserialize, Serialize};

/// L'écran Rang : courbes par file, histogramme des LP par partie, cartes par file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RankView {
    /// Aucune photo de rang.
    pub empty: bool,
    /// Surtitre : « 12 photos de rang ».
    pub kicker: String,
    /// Une carte par file suivie.
    pub cards: Vec<QueueCard>,
    /// Courbe de rang, `SVG` ; `None` sous deux photos par file.
    pub chart: Option<String>,
    /// Histogramme des LP par partie ; `None` sans variation enregistrée.
    pub bars: Option<RankBars>,
}

/// La carte d'une file : son rang à la dernière photo, ses victoires et sa variation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueueCard {
    /// Clé de la file (`RANKED_SOLO_5x5`).
    pub key: String,
    /// Nom de la file.
    pub name: String,
    /// Teinte (H d'`OKLCH`) de la carte.
    pub hue: u32,
    /// Couleur de la file (jeton du thème).
    pub color: String,
    /// Dégradé de la courbe.
    pub stops: Vec<String>,
    /// Rotation de l'orbite, en degrés par tour.
    pub spin: i32,
    /// Photos de la file.
    pub photos: usize,
    /// Aucune photo dans la file.
    pub empty: bool,
    /// Assez de photos pour une courbe.
    pub curve: bool,
    /// Palier et division : « Émeraude II » ; `None` sans photo.
    pub tier: Option<String>,
    /// Points de ligue de la dernière photo ; `None` sans photo.
    pub lp: Option<i64>,
    /// Victoires, défaites et taux de la dernière photo, `(valeur, libellé)` ; `None` si inconnus.
    pub stats: Option<Vec<(String, String)>>,
    /// Variation de LP et nombre de photos ; `None` sans photo.
    pub note: Option<String>,
}

/// L'histogramme des LP par partie classée en solo/duo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RankBars {
    /// Titre : « LP par partie · 20 dernières en solo/duo ».
    pub title: String,
    /// Moyenne : « Moyenne +4,3 LP ».
    pub mean: String,
    /// Histogramme, `SVG`.
    pub svg: String,
}

/// L'écran Progression d'un poste : grille, verdicts, schémas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProgressionView {
    /// Poste affiché (`top`…).
    pub role: String,
    /// Son libellé.
    pub role_label: String,
    /// Une puce par poste, avec ses parties analysées.
    pub chips: Vec<RoleChip>,
    /// Parties analysées au poste.
    pub games: usize,
    /// Aucune partie analysée au poste.
    pub empty: bool,
    /// Une ligne par métrique de la grille ; vide sans partie.
    pub rows: Vec<ProgressRow>,
    /// Note sous l'échantillon.
    pub sample_note: String,
    /// Schémas dégagés des dernières parties.
    pub patterns: Vec<PatternLine>,
}

/// La puce d'un poste.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoleChip {
    /// Poste.
    pub key: String,
    /// Libellé.
    pub label: String,
    /// Parties analysées à ce poste.
    pub n: i64,
    /// Teinte de la puce.
    pub hue: u32,
    /// Poste affiché.
    pub on: bool,
}

/// Une ligne de la grille du poste.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProgressRow {
    /// Clé de la métrique.
    pub metric: String,
    /// Libellé.
    pub label: String,
    /// Couleur de la ligne.
    pub color: String,
    /// Poids : « ●● » (principale) ou « ● ».
    pub weight: String,
    /// Valeur moyenne des dernières parties.
    pub you: String,
    /// Norme la plus récente, « — » sans.
    pub norm: String,
    /// Objectif le plus récent, « — » sans.
    pub objective: String,
    /// Verdict de la tendance.
    pub verdict: RowVerdict,
    /// Tendance (z glissant), `SVG`.
    pub spark: String,
    /// Délai d'entrée de la ligne, en ms.
    pub delay: u32,
}

/// Le verdict d'une tendance, ou la raison de son absence.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RowVerdict {
    /// `up`, `down`, `flat` ou `none`.
    pub kind: String,
    /// Texte affiché.
    pub text: String,
}

/// Une ligne de la liste des schémas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PatternLine {
    /// Texte.
    pub text: String,
    /// `bad`, `good` ou `muted`.
    pub tone: String,
}

/// L'écran Calibration d'une version du modèle de draft.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CalibrationView {
    /// Aucune prédiction avec une issue connue.
    pub empty: bool,
    /// Version affichée.
    pub version: Option<String>,
    /// Version courante du modèle.
    pub current: String,
    /// Une puce par version ayant des issues.
    pub versions: Vec<VersionChip>,
    /// Prédictions nécessaires au diagnostic.
    pub minimum: i64,
    /// Prédictions de la version affichée.
    pub n: usize,
    /// Assez de prédictions pour le diagnostic.
    pub enough: bool,
    /// Diagramme de fiabilité, `SVG`.
    pub chart: Option<String>,
    /// Prédit et observé par classe.
    pub table: Vec<CalibrationRow>,
    /// Score de Brier, formaté.
    pub brier: Option<String>,
    /// Facteur d'échelle, formaté.
    pub scale: Option<String>,
    /// Intervalle du facteur : « [0,82 ; 1,10] ».
    pub interval: Option<String>,
    /// Niveau de l'intervalle : « 90 % ».
    pub confidence: Option<String>,
    /// Ce que dit le facteur.
    pub verdict: Option<String>,
    /// Réglage suggéré pour la version courante.
    pub suggested: Option<CalibrationSuggested>,
    /// « Appliquer » est permis.
    pub can_apply: bool,
    /// Raison qui grise « Appliquer ».
    pub apply_reason: Option<String>,
    /// Message de la dernière application.
    pub message: Option<String>,
}

/// La puce d'une version du modèle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VersionChip {
    /// Version.
    pub name: String,
    /// Prédictions avec une issue.
    pub count: i64,
    /// Version affichée.
    pub on: bool,
}

/// Une classe du tableau prédit contre observé.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CalibrationRow {
    /// « 40 à 50 % ».
    pub range: String,
    /// Prédictions de la classe.
    pub n: usize,
    /// Probabilité prédite moyenne, « — » si la classe est vide.
    pub predicted: String,
    /// Taux observé, « — » si la classe est vide.
    pub observed: String,
}

/// Le réglage que le facteur suggère, de la valeur en vigueur à la valeur proposée.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CalibrationSuggested {
    /// `K_MATCHUP` : « 0,68 → 0,72 ».
    pub k_matchup: String,
    /// `K_SYNERGY`.
    pub k_synergy: String,
    /// `K_INTRINSIC`.
    pub k_intrinsic: String,
    /// Version : « spec43-v1 → spec43-v1+cal1 ».
    pub version: String,
}
