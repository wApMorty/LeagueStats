//! L'écran « En partie » (`en_partie_view` de `src/client/en_partie.py`) : les clés des dictionnaires
//! du Python sont les noms des champs. Aucun identifiant de joueur n'y figure : l'éclaireur est lu par
//! nom de champion. La courbe est un `SVG` en texte, posé tel quel.

use serde::{Deserialize, Serialize};

use super::PlanView;

/// L'écran : sans partie (`idle`), ou en cours (`live`) / finie (`ended`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum IngameView {
    /// La partie, sa win chance, son build.
    Live(Box<IngameLive>),
    /// Pas de partie.
    Idle(Box<IngameIdle>),
}

/// Pas de partie en cours.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IngameIdle {
    /// Toujours `idle`.
    pub state: String,
    /// Commande qui entraîne le modèle de win chance.
    pub train_command: String,
    /// Le face-à-face de la draft.
    pub analysis: Option<AnalysisView>,
    /// Le plan de jeu.
    pub plan: Option<PlanView>,
}

/// Une partie en cours ou finie.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IngameLive {
    /// `live` ou `ended`.
    pub state: String,
    /// Commande qui entraîne le modèle de win chance.
    pub train_command: String,
    /// Temps de jeu, `m:ss`.
    pub clock: String,
    /// Win chance, en %, sans modèle `None`.
    pub p: Option<i64>,
    /// Sa variation de la dernière minute, en points.
    pub delta: Option<i64>,
    /// Pas de modèle de win chance entraîné.
    pub model_missing: bool,
    /// Points de la série.
    pub points: usize,
    /// La courbe de win chance.
    pub curve: CurveView,
    /// Le plan d'objets.
    pub build: BuildView,
    /// Le face-à-face de la draft.
    pub analysis: Option<AnalysisView>,
    /// Le plan de jeu.
    pub plan: Option<PlanView>,
}

/// La courbe de win chance en direct.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CurveView {
    /// Le tracé (`SVG`), `None` sous deux points.
    pub chart: Option<String>,
    /// Ce qu'il faut en dire.
    pub note: Option<String>,
}

/// Le plan d'objets : indisponible, ou celui de la draft avec le suivi des achats.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum BuildView {
    /// Le Live Coach n'a pas écrit de build.
    Missing(BuildMissing),
    /// Le plan d'objets.
    Plan(Box<BuildPlan>),
}

/// Pas de plan d'objets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildMissing {
    /// Toujours faux.
    pub available: bool,
}

/// Plan d'objets de la draft, suivi des achats et ordre des compétences.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildPlan {
    /// Toujours vrai.
    pub available: bool,
    /// Nom de la build : « Yorick top ».
    pub label: Option<String>,
    /// Les blocs d'objets : départ, core, bottes…
    pub blocks: Vec<BuildBlock>,
    /// Adaptations au duel.
    pub substitutions: Vec<BuildSub>,
    /// L'API de la partie sert les objets achetés.
    pub tracking: bool,
    /// Le prochain objet à acheter.
    pub next: Option<NextItem>,
    /// Le plan principal est acheté.
    pub complete: bool,
    /// L'ordre des compétences.
    pub skills: Option<BuildSkills>,
}

/// Un bloc d'objets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildBlock {
    /// Titre : « Core (45%) ».
    pub title: String,
    /// Ses objets.
    pub items: Vec<BuildItem>,
}

/// Un objet du plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildItem {
    /// Identifiant de l'objet.
    pub id: i64,
    /// Son nom.
    pub name: String,
    /// Son image (`/assets/item/3071.png`).
    pub img: String,
    /// Déjà acheté.
    pub owned: bool,
}

/// Le prochain objet : l'objet du plan, son coût restant et l'or du joueur.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NextItem {
    /// Identifiant de l'objet.
    pub id: i64,
    /// Son nom.
    pub name: String,
    /// Son image.
    pub img: String,
    /// Toujours faux.
    pub owned: bool,
    /// Or qu'il reste à payer, composants possédés déduits.
    pub cost: Option<i64>,
    /// Or du joueur.
    pub gold: Option<i64>,
    /// Or qui manque ; 0 : achetable maintenant.
    pub missing: Option<i64>,
}

/// Une adaptation de la build au duel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildSub {
    /// Catégorie : « Bottes ».
    pub category: String,
    /// L'ancien choix.
    pub old: Option<String>,
    /// Le nouveau.
    pub new: String,
    /// Pourquoi : « 40% vs 9% en général (80 parties) ».
    pub reason: String,
}

/// L'ordre des compétences.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildSkills {
    /// « Q > E > W ».
    pub max_order: String,
    /// La montée des premiers niveaux.
    pub levels: String,
    /// Part des parties, en %.
    pub playrate: i64,
    /// Niveaux actuels : « Q 5 W 1 ».
    pub current: String,
}

/// Le face-à-face de la draft.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnalysisView {
    /// Une ligne par lane.
    pub rows: Vec<FaceRow>,
    /// Win chance affichée, en %.
    pub probability: f64,
    /// Écart entre les deux camps : « +3.4 ».
    pub diff: String,
    /// Libellé de l'évaluation.
    pub evaluation: String,
    /// La ligne d'état des postes.
    pub reality: Option<RealityLine>,
}

/// Une lane du face-à-face.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FaceRow {
    /// Le champion allié.
    pub ally: Option<FaceScore>,
    /// Le champion ennemi.
    pub enemy: Option<FaceScore>,
    /// Le duel direct.
    pub duel: FaceDuel,
}

/// Un champion du face-à-face ; `thin` quand ses données sont trop minces pour être chiffrées.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FaceScore {
    /// Son nom affiché.
    pub name: String,
    /// Son portrait.
    pub img: Option<String>,
    /// Données trop minces.
    pub thin: bool,
    /// Matchups, en points.
    pub matchup: Option<String>,
    /// Synergies, en points.
    pub synergy: Option<String>,
    /// Matchups et synergies.
    pub total: Option<String>,
    /// Infobulle du total.
    pub detail: Option<String>,
    /// Son poste a été corrigé en partie.
    pub corrected: bool,
    /// La pastille de forme du joueur.
    pub form: Option<FormPill>,
}

/// La forme d'un joueur sur son champion : ΔP moyen, ou taux de victoire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FormPill {
    /// « +2.1 », « 60 % V », « … » ou « — ».
    pub label: String,
    /// `neutral`, `low`, `mid` ou `high`.
    pub tone: String,
    /// Parties de la fenêtre.
    pub n: usize,
    /// Moins de parties que la fenêtre.
    pub short: bool,
    /// Une ligne d'infobulle par fenêtre.
    pub detail: Vec<String>,
    /// Parties dont l'impact reste à lire.
    pub pending: usize,
}

/// Le duel direct : camp avantagé et chevrons.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FaceDuel {
    /// `none`, `even`, `ally` ou `enemy`.
    pub side: String,
    /// Paliers franchis.
    pub chevrons: usize,
    /// « +3.4 », ou « ? ».
    pub text: String,
}

/// La ligne d'état des postes vérifiés en partie.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RealityLine {
    /// `ok`, `corrected` ou `partial`.
    pub state: String,
    /// Le texte.
    pub text: String,
}
