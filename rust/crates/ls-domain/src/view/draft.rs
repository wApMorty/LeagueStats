//! Vue de la draft (`stage_view` de `src/client/draft_view.py`) : les clés des dictionnaires du Python
//! sont les noms des champs. Textes déjà formatés, adresses d'images à passer par `api::image_url`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// L'écran de draft : vide hors champ select (`{"empty": true}`), sinon la scène entière.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum StageView {
    /// La draft est quittée, ou n'a pas encore commencé.
    Empty(Empty),
    /// La scène.
    Full(Box<Stage>),
}

/// Vue d'une page sans contenu : `{"empty": true}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Empty {
    /// Toujours vrai.
    pub empty: bool,
}

impl Empty {
    /// La vue vide.
    pub const VIEW: Self = Self { empty: true };
}

impl StageView {
    /// La scène, `None` si la vue est vide.
    #[must_use]
    pub fn stage(&self) -> Option<&Stage> {
        match self {
            Self::Full(stage) => Some(stage),
            Self::Empty(_) => None,
        }
    }
}

/// Tout ce que `partials/draft_stage.html` dessine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stage {
    /// Toujours faux.
    pub empty: bool,
    /// Première ouverture de l'écran : les animations d'entrée prennent leur délai.
    pub intro: bool,
    /// Titre de la rangée des recommandations.
    pub rec_title: String,
    /// Sous-titre : pool et champions sans données.
    pub rec_sub: String,
    /// Texte d'une rangée de recommandations vide.
    pub rec_empty: String,
    /// `ban`, `pick_turn`, `pick_wait`, `locked` ou `final`.
    pub phase: String,
    /// Titre de la phase.
    pub title: String,
    /// Conseil de la phase.
    pub advice: String,
    /// Mon poste, en libellé court (vide si inconnu).
    pub role: String,
    /// Les deux sceaux.
    pub seals: Seals,
    /// Demandes d'échange reçues.
    pub swap_requests: Vec<SwapRequest>,
    /// Conseil d'échange de place.
    pub pick_advice: Option<PickAdvice>,
    /// Les bans de l'en-tête.
    pub strips: Strips,
    /// La sélection de skin du champion verrouillé.
    pub skin: SkinRow,
    /// Cartes de pick.
    pub recs: Vec<RecCard>,
    /// Cartes de ban.
    pub ban_cards: Vec<BanCard>,
    /// Champions du pool sans données.
    pub skipped: Vec<Skipped>,
    /// Nom du pool actif.
    pub pool_name: Option<String>,
    /// Stratégies du sélecteur.
    pub strategies: Vec<StrategyChoice>,
    /// Les deux probabilités de la jauge.
    pub balance: Balance,
    /// Ce que l'écran lit à chaque rafraîchissement.
    pub state: StageState,
}

/// Les deux sceaux : moi à la pointe haute, mes alliés puis les adversaires sur les branches.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Seals {
    /// Mes alliés, du plus haut au plus bas de la pointe.
    pub allies: Vec<Member>,
    /// Les adversaires.
    pub foes: Vec<Member>,
    /// Moi.
    pub me: Option<Me>,
}

/// Un joueur d'un sceau.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Member {
    /// `ally` ou `enemy`.
    pub team: String,
    /// Cellule du LCU ; `None` pour un emplacement que le LCU ne liste pas encore.
    pub cell_id: Option<i64>,
    /// Champion verrouillé (0 : aucun).
    pub champion_id: u32,
    /// Nom affiché.
    pub name: String,
    /// Portrait ; `None` si caché ou inconnu.
    pub img: Option<String>,
    /// Poste, en libellé court.
    pub role: String,
    /// État : « verrouillé », « survol », « déduit 80 % »…
    pub status: String,
    /// Rang de pick, 1 à 10.
    pub order: Option<u32>,
    /// Boutons d'échange de la légende.
    pub swap: Vec<SwapButton>,
    /// C'est son tour.
    pub acting: bool,
    /// Rien à montrer : une rune tourne à la place du portrait.
    pub pending: bool,
    /// Champion survolé, pas encore verrouillé.
    pub hovering: bool,
    /// Position `--l`, en pixels.
    pub left: f64,
    /// Position `--t`, en pixels.
    pub top: f64,
    /// Délai de l'animation d'entrée, en ms.
    pub delay: u32,
}

/// Un bouton d'échange (`d-swap`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SwapButton {
    /// `pick_order` ou `position`.
    pub kind: String,
    /// `request` ou `cancel`.
    pub action: String,
    /// État du LCU, en minuscules.
    pub state: String,
    /// Texte du bouton.
    pub label: String,
    /// Infobulle.
    pub title: String,
    /// L'échange d'ordre conseillé.
    pub advised: bool,
}

/// Mon emplacement, à la pointe haute.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Me {
    /// Ma cellule.
    pub cell_id: Option<i64>,
    /// Mon rang de pick.
    pub order: Option<u32>,
    /// C'est mon tour.
    pub acting: bool,
    /// Mon champion verrouillé (0 : aucun).
    pub champion_id: u32,
    /// Son nom, « Choisir » sans champion.
    pub name: String,
    /// Portrait (verrouillé ou survolé).
    pub img: Option<String>,
    /// Mon poste.
    pub role: String,
    /// Champion verrouillé.
    pub locked: bool,
    /// « verrouillé », « survol » ou « intention ».
    pub state: String,
    /// Opacité du portrait : 1 verrouillé, 0,6 sinon.
    pub opacity: f64,
}

/// Une demande d'échange reçue, pour le bandeau.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SwapRequest {
    /// `pick_order` ou `position`.
    pub kind: String,
    /// Cellule de l'autre joueur.
    pub cell_id: Option<i64>,
    /// La phrase.
    pub text: String,
    /// Le gain estimé par le modèle.
    pub gain: Option<String>,
}

/// Le conseil d'échange de place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PickAdvice {
    /// La phrase.
    pub text: String,
}

/// Les bans de l'en-tête.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Strips {
    /// Le mien.
    pub me: BanSlot,
    /// Ceux de mon camp.
    pub allies: Vec<BanSlot>,
    /// Ceux des adversaires.
    pub foes: Vec<BanSlot>,
}

/// Un emplacement de ban.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct BanSlot {
    /// Champion banni ou visé.
    pub champion_id: Option<u32>,
    /// Son nom.
    pub name: Option<String>,
    /// Son portrait.
    pub img: Option<String>,
    /// `done`, `aim`, `open` ou `hidden`.
    pub state: String,
}

/// La sélection de skin du champion verrouillé.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct SkinRow {
    /// Le client a répondu.
    pub available: bool,
    /// Les skins du champion.
    pub cards: Vec<SkinCard>,
    /// Le skin choisi.
    pub chosen_id: i64,
    /// Son nom.
    pub chosen_name: String,
    /// Skins possédés.
    pub owned: usize,
    /// Illustration du skin choisi.
    pub splash: Option<String>,
}

/// Un skin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkinCard {
    /// Identifiant du skin.
    pub id: i64,
    /// Numéro dans Data Dragon.
    pub num: i64,
    /// Nom affiché.
    pub name: String,
    /// Possédé.
    pub owned: bool,
    /// Écran de chargement.
    pub img: Option<String>,
}

/// Une carte de pick.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecCard {
    /// Champion.
    pub champion_id: Option<u32>,
    /// Son nom.
    pub name: String,
    /// Son portrait.
    pub img: Option<String>,
    /// Teinte `OKLCH` de la carte.
    pub hue: String,
    /// « 651,9k games ».
    pub games: String,
    /// Victoire prédite : « 45,10 % ».
    pub win: String,
    /// Écart à la position actuelle : « +3,2 pts ».
    pub delta: Option<String>,
    /// L'écart est positif (ou absent).
    pub up: bool,
    /// Ligne de justification.
    pub line: String,
    /// Délai de l'animation d'entrée, en ms.
    pub delay: u32,
}

/// Une carte de ban.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BanCard {
    /// Champion.
    pub champion_id: Option<u32>,
    /// Son nom.
    pub name: String,
    /// Son portrait.
    pub img: Option<String>,
    /// Teinte `OKLCH` de la carte.
    pub hue: String,
    /// « +5,9 ».
    pub gain: String,
    /// Ta meilleure réponse.
    pub line: String,
    /// Délai de l'animation d'entrée, en ms.
    pub delay: u32,
}

/// Un champion du pool écarté du classement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Skipped {
    /// Nom du champion.
    pub champion: String,
    /// Ses parties.
    pub games: i64,
    /// Toujours `no_data`.
    pub reason: String,
    /// Son identifiant.
    pub champion_id: Option<u32>,
}

/// Une stratégie du sélecteur.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StrategyChoice {
    /// Son nom.
    pub name: String,
    /// C'est la stratégie active.
    pub active: bool,
}

/// Les probabilités de la jauge.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Balance {
    /// Position actuelle.
    pub base: Option<f64>,
    /// Si l'on joue le premier du classement.
    pub projected: Option<f64>,
}

/// L'état que l'écran relit à chaque rafraîchissement : chrono, balance, sélection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StageState {
    /// Comme [`Stage::phase`].
    pub phase: String,
    /// `ban` ou `pick`.
    pub kind: Option<String>,
    /// C'est mon tour.
    pub my_turn: bool,
    /// Temps restant de la phase, en ms.
    pub time_left_ms: Option<i64>,
    /// Durée de la phase, en ms.
    pub time_total_ms: Option<i64>,
    /// Position actuelle.
    pub base: Option<f64>,
    /// Position si l'on joue le premier du classement.
    pub projected: Option<f64>,
    /// La probabilité que montre la jauge sans sélection.
    pub shown: Option<f64>,
    /// Victoire prédite de chaque champion libre, par identifiant.
    pub win: BTreeMap<String, f64>,
    /// Le champion que je survole (0 : aucun).
    pub hover_id: u32,
    /// Le champion que j'ai verrouillé (0 : aucun).
    pub locked_id: u32,
    /// Le skin choisi.
    pub skin_id: i64,
    /// Empreinte de ce dont dépend la page de runes.
    pub loadout: String,
    /// Mon ban posé (0 : aucun).
    pub my_ban_id: u32,
    /// Mon ban survolé (0 : aucun).
    pub ban_hover_id: u32,
    /// Identifiants des cartes de pick.
    pub recs: Vec<Option<u32>>,
    /// Identifiants des cartes de ban, le meilleur d'abord.
    pub bans: Vec<Option<u32>>,
    /// Nom de chaque champion de `win` et des cartes.
    pub names: BTreeMap<String, String>,
}
