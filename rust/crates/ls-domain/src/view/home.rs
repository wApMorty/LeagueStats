//! Vue de l'accueil (`home_view` et `axes_view` de `src/client/home.py`) : les clés des dictionnaires
//! du Python sont les noms des champs. Le SVG de la courbe de rang est une chaîne prête à poser.

use serde::{Deserialize, Serialize};

/// L'accueil du coaching : rang, écran Résultats, puis axes de travail.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HomeView {
    /// Surtitre : « Coaching · rôle principal Top ».
    pub kicker: String,
    /// État de la base : parties capturées et âge de la dernière.
    pub status: String,
    /// Au moins une partie capturée (point vert).
    pub fresh: bool,
    /// Carte de rang de la colonne ; `None` sans photo de rang.
    pub rank: Option<RankCard>,
    /// Session en cours : « Session en cours : 5 parties · 2 V · 3 D ».
    pub session: String,
    /// Dernières parties.
    pub last: LastGames,
    /// Tableaux de l'écran Résultats : or à 15 min, durée, rang en session.
    pub tables: Vec<ResultTable>,
    /// Quatrième tableau : le conseil n° 1 suivi ou non.
    pub adherence: Option<ResultTable>,
    /// Parties à partir desquelles une ligne affiche son taux de victoires.
    pub rate_min: usize,
    /// Les places d'axe.
    pub axes: Option<AxesView>,
}

/// Carte de rang : la file solo/duo, à défaut la flexible.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RankCard {
    /// Nom de la file.
    pub name: String,
    /// Teinte (H d'`OKLCH`) de la carte.
    pub hue: u32,
    /// Palier et division : « Émeraude II ».
    pub tier: String,
    /// Points de ligue.
    pub lp: i64,
    /// Variation de LP et nombre de photos.
    pub note: String,
    /// Courbe de rang des 30 derniers jours, `SVG` ; `None` sous deux photos.
    pub spark: Option<String>,
}

/// Les dernières parties, la plus récente d'abord.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LastGames {
    /// Titre : « 20 dernières parties · 12 V · 8 D ».
    pub title: String,
    /// Les parties.
    pub games: Vec<LastGame>,
}

/// Une partie de la liste.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LastGame {
    /// Adresse de la partie.
    pub href: String,
    /// Nom du champion.
    pub champion: String,
    /// Portrait (`/assets/champion/Ahri.png`) ; `None` si Data Dragon ne le connaît pas.
    pub portrait: Option<String>,
    /// Victoire.
    pub win: bool,
    /// « Victoire » ou « Défaite ».
    pub outcome: String,
    /// Durée, `mm:ss`.
    pub duration: String,
}

/// Un tableau de l'écran Résultats.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResultTable {
    /// Titre.
    pub title: String,
    /// Une ligne par case.
    pub rows: Vec<ResultRow>,
}

/// Une ligne de tableau.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResultRow {
    /// Libellé de la case.
    pub label: String,
    /// Parties.
    pub games: usize,
    /// Bilan : « 12–8 ».
    pub record: String,
    /// Taux de victoires, « — » sous le seuil.
    pub rate: String,
    /// Part des victoires pour la barre, 0 sans partie.
    pub win_pct: i64,
    /// Assez de parties pour afficher le taux.
    pub reliable: bool,
    /// Infobulle.
    pub hint: String,
}

/// Les places d'axe de l'accueil.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AxesView {
    /// Poste principal ; `None` sans partie analysée.
    pub role: Option<String>,
    /// Son libellé.
    pub role_label: Option<String>,
    /// Les axes actifs, puis les places libres.
    pub cards: Vec<GoalSlot>,
    /// Métriques qu'on peut encore choisir au poste.
    pub options: Vec<GoalOption>,
    /// « 1 axe actif sur 2 ».
    pub note: String,
    /// Message de la dernière écriture.
    pub notice: Option<String>,
    /// Parties analysées qu'il faut au coach pour proposer un axe.
    pub minimum: usize,
}

/// Une place d'axe : un axe actif, ou une place libre.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum GoalSlot {
    /// Un axe actif.
    Goal(GoalCard),
    /// Une place libre.
    Free(FreeCard),
}

/// Un axe actif.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GoalCard {
    /// Identifiant de l'axe.
    pub id: i64,
    /// Teinte de la carte.
    pub hue: u32,
    /// « Axe 1 · fixé par toi ».
    pub tag: String,
    /// Libellé de la métrique.
    pub label: String,
    /// Poste.
    pub role: String,
    /// Cible affichée.
    pub target: String,
    /// Verdicts des dernières parties, du plus ancien au plus récent ; `None` : pas encore jugée.
    pub marks: Vec<Option<bool>>,
    /// « Tenu 4 fois sur les 5 dernières · acquis à 4 sur 5 ».
    pub hold: String,
    /// « Actif depuis 7 parties ».
    pub since: String,
}

/// Une place libre, avec la proposition du coach pour la première.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FreeCard {
    /// Teinte de la carte.
    pub hue: u32,
    /// La proposition du coach.
    pub proposal: Option<Proposal>,
}

/// L'axe que le coach propose.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proposal {
    /// Métrique.
    pub metric: String,
    /// `norm` ou `objective`.
    pub reference: String,
    /// Pourquoi, en une phrase.
    pub text: String,
}

/// Une métrique à choisir.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GoalOption {
    /// Nom de la métrique.
    pub metric: String,
    /// Son libellé.
    pub label: String,
}
