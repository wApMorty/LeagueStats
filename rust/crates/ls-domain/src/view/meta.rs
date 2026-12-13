//! L'écran Méta du poste (`meta_view` de `src/client/meta_poste.py`, `aside_view` de `pool_swipe.py`) : les
//! clés des dictionnaires du Python sont les noms des champs.

use serde::{Deserialize, Serialize};

use super::pool::{Portrait, TreePayload};

/// Ce que la page affiche : les matrices des postes, l'histogramme des tirages, l'ordre de pick et, à
/// côté, le panneau du pool et du générateur.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MetaView {
    /// Pas assez de matchups pour tracer les matrices.
    pub empty: bool,
    /// Dépendance de chaque poste aux adversaires de chaque poste.
    pub matchups: Option<MetaMatrix>,
    /// Dépendance de chaque poste aux alliés de chaque poste ; `None` sans synergies.
    pub synergies: Option<MetaMatrix>,
    /// Les cinq postes, celui de la page allumé.
    pub lanes: Vec<MetaLane>,
    /// Les colonnes de l'histogramme, symétriques autour de 0 ; vide sans tirage.
    pub histogram: Vec<MetaColumn>,
    /// La ligne de pick conseillée ; vide sans matchups.
    pub picks: Vec<MetaPick>,
    /// Le panneau du pool du poste et du générateur.
    pub aside: MetaAside,
}

/// Un poste du sélecteur.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MetaLane {
    /// Le poste (`top`, `middle`…).
    pub key: String,
    /// Son libellé (`Mid`, `Bot`).
    pub label: String,
    /// C'est le poste de la page.
    pub on: bool,
}

/// Une matrice de dépendance : une ligne et une colonne par poste.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MetaMatrix {
    /// L'en-tête des colonnes.
    pub columns: Vec<MetaHead>,
    /// Une ligne par poste.
    pub rows: Vec<MetaRow>,
}

/// Un en-tête de colonne.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MetaHead {
    /// Le libellé du poste.
    pub label: String,
    /// C'est le poste de la page.
    pub mine: bool,
}

/// Une ligne de matrice.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MetaRow {
    /// Le libellé du poste.
    pub label: String,
    /// C'est le poste de la page.
    pub mine: bool,
    /// Une case par poste ; `None` sans mesure pour ce couple.
    pub cells: Vec<Option<MetaCell>>,
}

/// Une case : l'écart à la moyenne de la ligne.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MetaCell {
    /// « +12 % », ou « — » sans signal mesurable.
    pub text: String,
    /// `up`, `down` ou vide.
    pub tone: String,
    /// L'intensité de la couleur, de 0 à 1.
    pub alpha: f64,
    /// Le texte au survol.
    pub title: String,
    /// La case touche le poste de la page.
    pub mine: bool,
}

/// Une colonne de l'histogramme.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MetaColumn {
    /// Le repère de l'axe, vide une colonne sur deux.
    pub label: String,
    /// `up`, `down` ou vide.
    pub tone: String,
    /// Les champions de la colonne, du plus proche de 0 au plus éloigné.
    pub champions: Vec<MetaDraw>,
}

/// Un champion de l'histogramme.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MetaDraw {
    /// Son nom.
    pub name: String,
    /// L'adresse de son portrait.
    pub img: Option<String>,
    /// Son tirage, en points (« +0,12 »).
    pub value: String,
    /// Il est dans le pool du poste.
    pub mine: bool,
}

/// Un pick de la ligne conseillée.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MetaPick {
    /// Le rang du pick, de 1 à 10.
    pub slot: usize,
    /// `blue` ou `red`.
    pub side: String,
    /// Le libellé du poste.
    pub label: String,
    /// C'est le poste de la page.
    pub mine: bool,
}

/// Le panneau latéral : le générateur, les exclusions, le pool du poste et sa première carte.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MetaAside {
    /// Le poste.
    pub lane: String,
    /// Le pool résolu du poste ; `None` sans pool.
    pub pool: Option<AsidePool>,
    /// La première carte d'échange ; `None` sans suggestion.
    pub card: Option<SwapCardView>,
    /// Le nombre de cartes de la pile.
    pub remaining: usize,
    /// Pourquoi il n'y a pas de carte.
    pub message: Option<String>,
    /// « du 20 nov. », ou « inconnues ».
    pub version_label: String,
    /// La confirmation ou le refus de la dernière action.
    pub notice: Option<String>,
    /// L'arbre de décision du pool du poste.
    pub tree: Option<TreePayload>,
    /// Le glisser minimal d'une carte, en pixels.
    pub drag_px: u32,
    /// Les tailles de pool proposées.
    pub sizes: Vec<usize>,
    /// La taille choisie.
    pub size: usize,
    /// Le mode de calcul choisi : `moyenne` ou `actuel`.
    pub mode: String,
    /// Les champions exclus du générateur.
    pub exclusions: Vec<Portrait>,
    /// Tous les champions de la base, par nom : les choix de la saisie d'exclusion.
    pub champion_names: Vec<String>,
    /// Le pool généré, s'il est déjà calculé.
    pub generated: Option<GeneratedView>,
}

/// Le pool du poste.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AsidePool {
    /// Son nom.
    pub name: String,
    /// Ses champions.
    pub champions: Vec<Portrait>,
    /// Le pool est à l'utilisateur.
    pub editable: bool,
}

/// Une carte d'échange : l'entrant prend la place du sortant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SwapCardView {
    /// Le champion qui entre.
    pub incoming: Portrait,
    /// Le champion qui sort.
    pub outgoing: Portrait,
    /// Le gain, en points de winrate (« +0,31 »).
    pub gain: String,
    /// La part contre-pick du gain.
    pub counter_gain: String,
    /// La part blind du gain.
    pub blind_gain: String,
    /// Le gain est sous le bruit entre deux scrapes.
    pub below_noise: bool,
    /// Les adversaires où le pool gagne le plus.
    pub wins: Vec<Duel>,
    /// Les adversaires où le pool perd le plus.
    pub losses: Vec<Duel>,
}

/// Un adversaire et l'écart de valeur du pool face à lui.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Duel {
    /// Son nom.
    pub name: String,
    /// L'écart, en points (« +0,40 »).
    pub delta: String,
}

/// Le pool généré.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeneratedView {
    /// Ses champions, meilleur blind d'abord.
    pub champions: Vec<GeneratedChampion>,
    /// Le score moyen (« +1,20 »).
    pub score: String,
    /// Le score de chaque scrape, du plus récent au plus ancien.
    pub per_scrape: Vec<String>,
    /// L'écart avec le pool du poste ; `None` sans pool.
    pub gap: Option<String>,
    /// L'arbre de décision du pool généré.
    pub tree: Option<TreePayload>,
    /// Le nombre de candidats examinés.
    pub candidates: usize,
}

/// Un champion du pool généré.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeneratedChampion {
    /// Son nom.
    pub name: String,
    /// L'adresse de son portrait.
    pub img: Option<String>,
    /// Son blind (« +0,42 »).
    pub blind: String,
    /// Sa part de contre-pick (« 38 % »).
    pub counter_share: String,
}
