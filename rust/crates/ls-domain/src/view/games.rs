//! Écrans Parties et page d'une partie (`games_view` et `game_page` de `src/client/review.py`) : les clés
//! des dictionnaires du Python sont les noms des champs. Les graphiques `SVG` sont des chaînes prêtes à
//! poser. Un champ que le gabarit ne lit pas (`events`, `pid`, `impact`…) n'est pas porté.

use serde::{Deserialize, Serialize};

/// La liste des parties capturées, de la plus récente à la plus ancienne.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GamesView {
    /// Aucune partie lisible.
    pub empty: bool,
    /// Les parties.
    pub rows: Vec<GameListRow>,
    /// « 12 parties capturées · 7 V · 5 D » ; vide sans partie.
    pub summary: String,
}

/// Une partie de la liste.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameListRow {
    /// Identifiant de la partie.
    pub game_id: i64,
    /// Adresse de la page de la partie.
    pub href: String,
    /// Victoire.
    pub win: bool,
    /// Champion du joueur.
    pub champion: String,
    /// Portrait ; `None` si Data Dragon ne le connaît pas.
    pub portrait: Option<String>,
    /// Poste ; `None` si la partie n'est pas analysée.
    pub role: Option<String>,
    /// Adversaire de voie.
    pub opponent: Option<String>,
    /// « 7 / 2 / 5 ».
    pub kda: String,
    /// Durée, `mm:ss`.
    pub duration: String,
    /// Nom de la file.
    pub queue: String,
    /// « 20 nov. ».
    pub date: String,
    /// « il y a 2 h ».
    pub ago: String,
    /// Variation de LP : « +18 LP ».
    pub lp: Option<String>,
    /// Impact du joueur : « +4,2 pts ».
    pub impact: Option<String>,
}

/// La page d'une partie : sa revue, ses graphiques et ses tableaux.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GamePage {
    /// Identifiant de la partie.
    pub game_id: i64,
    /// La revue qui suit la partie (`/postgame`), non la partie consultée plus tard.
    pub review: bool,
    /// Surtitre : « Partie du 20 nov. · il y a 2 h ».
    pub kicker: String,
    /// Victoire.
    pub win: bool,
    /// « Victoire » ou « Défaite ».
    pub title: String,
    /// Champion du joueur.
    pub champion: String,
    /// Poste.
    pub role: Option<String>,
    /// Adversaire de voie.
    pub opponent: Option<String>,
    /// Durée, `mm:ss`.
    pub duration: String,
    /// Nom de la file.
    pub queue: String,
    /// « 20 nov. ».
    pub date: String,
    /// « il y a 2 h ».
    pub ago: String,
    /// « 53,7 % · modèle wp-d819a71d » ; `None` sans prédiction rattachée.
    pub predicted: Option<String>,
    /// Courbe de win chance, `SVG` ; `None` si elle n'est pas calculable.
    pub curve: Option<String>,
    /// Pourquoi il n'y a pas de courbe.
    pub curve_note: Option<String>,
    /// Pourquoi il n'y a pas d'impact.
    pub impact_note: Option<String>,
    /// Impact par événement.
    pub impact: GameImpact,
    /// Les morts avant 14 min ; `None` sans timeline.
    pub deaths: Option<GameDeaths>,
    /// Le classement des dix joueurs ; `None` sans impact lisible.
    pub ranking: Option<GameRanking>,
    /// L'encart LP ; `None` sans photo de rang.
    pub lp: Option<LpGain>,
    /// Les axes de travail jugés sur la partie.
    pub axes: Vec<GameAxis>,
    /// Les écarts à la norme et à l'objectif.
    pub findings: Vec<GameFinding>,
}

/// L'impact par événement d'une partie.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameImpact {
    /// Des impacts sont calculés pour cette partie.
    pub available: bool,
    /// Les plus gros événements, dans l'ordre de la partie, avec leur barre.
    pub stack: Vec<StackEvent>,
    /// Les événements qui ont le plus coûté au joueur.
    pub costly: Vec<TopEvent>,
    /// Les événements qui ont le plus rapporté au joueur.
    pub profitable: Vec<TopEvent>,
    /// L'impact attribué au joueur, en points : « +4,2 ».
    pub attributed: Option<String>,
    /// Ce que les événements n'attribuent à personne ; `None` si le modèle a changé.
    pub residual: Option<String>,
}

/// Un événement de la pile d'impact : sa ligne et sa barre divergente.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StackEvent {
    /// Instant, `mm:ss`.
    pub time: String,
    /// « Kill sur Ahri », « Tour détruite »…
    pub label: String,
    /// L'événement concerne le joueur.
    pub mine: bool,
    /// ΔP de l'équipe du joueur.
    pub delta: f64,
    /// ΔP en points : « −3,2 ».
    pub delta_text: String,
    /// Couleur de la barre et du texte.
    pub color: String,
    /// Départ de la barre, en %.
    pub left: f64,
    /// Largeur de la barre, en %.
    pub width: f64,
    /// Délai de l'animation, en ms.
    pub delay: i64,
}

/// Un événement des listes « les plus coûteux » et « les plus rentables ».
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TopEvent {
    /// Instant, `mm:ss`.
    pub time: String,
    /// « Mort solo », « Kill sur Ahri »…
    pub label: String,
    /// Qui l'a fait : « tué par Ahri », « toi, Lux » ; vide si personne.
    pub who: String,
    /// ΔP en points.
    pub delta_text: String,
    /// Couleur du texte.
    pub color: String,
}

/// Les morts du joueur avant la fin de la phase de lane.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameDeaths {
    /// Les morts.
    pub rows: Vec<DeathRow>,
    /// Combien n'ont pas été échangées.
    pub untraded: usize,
    /// Les taux mesurés du poste ; `None` hors des cinq postes.
    pub rates: Option<String>,
}

/// Une mort.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeathRow {
    /// Instant, `mm:ss`.
    pub time: String,
    /// Le tueur, « Tourelle / sbires » sans joueur.
    pub killer: String,
    /// Mort solo.
    pub solo: bool,
    /// L'événement qui l'a échangée : « Tour 12:04 » ; `None` sans contrepartie.
    pub traded: Option<String>,
    /// ΔP : « −5,0 pts », « — » si inconnu.
    pub delta_text: String,
}

/// Le classement des deux équipes, la plus proche du joueur d'abord.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameRanking {
    /// Les deux équipes.
    pub teams: Vec<RankTeam>,
}

/// Une équipe du classement.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RankTeam {
    /// Équipe victorieuse.
    pub win: bool,
    /// Équipe du joueur.
    pub mine: bool,
    /// Ses joueurs, du plus au moins impactant.
    pub players: Vec<RankPlayer>,
}

/// Un joueur du classement.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RankPlayer {
    /// Rang dans son équipe, à partir de 1.
    pub rank: usize,
    /// Champion.
    pub champion: String,
    /// Portrait ; `None` si Data Dragon ne le connaît pas.
    pub portrait: Option<String>,
    /// Poste.
    pub role: Option<String>,
    /// « 7 / 2 / 5 ».
    pub kda: String,
    /// C'est le joueur.
    pub me: bool,
    /// `MVP` ou `ACE` pour le premier de son équipe ; `None` sinon, et en remake.
    pub badge: Option<String>,
    /// `gain` ou `cost`.
    pub tone: String,
    /// Impact en points : « +4,2 ».
    pub impact_text: String,
    /// Départ de la barre divergente, en %.
    pub left: f64,
    /// Largeur de la barre, en %.
    pub width: f64,
}

/// L'encart LP de la revue (`lp_view`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LpGain {
    /// Variation affichée : « +18 », « 0 » ; `None` si elle est inconnue.
    pub delta: Option<String>,
    /// `gain`, `loss` ou `flat`.
    pub tone: String,
    /// Valeur absolue, pour le compteur.
    pub value: i64,
    /// « Émeraude II · 45 LP ».
    pub rank: String,
    /// « remake » pour une variation nulle après une reddition précoce.
    pub note: Option<String>,
}

/// Un axe de travail jugé sur la partie.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameAxis {
    /// L'axe est tenu.
    pub held: bool,
    /// « Axe « CS @10 » : tenu (62, cible ≥ 60) ».
    pub text: String,
}

/// Un écart à la norme et à l'objectif.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameFinding {
    /// Libellé de la métrique.
    pub label: String,
    /// Valeur du joueur, formatée.
    pub value: String,
    /// « norme 58 · obj. 64 » ; « — » sans référence.
    pub reference: String,
    /// Meilleur que la norme.
    pub good: bool,
}
