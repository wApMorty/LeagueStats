//! État d'une draft (`state.py`) : picks, bans, cellules, postes inférés.
//!
//! Les identifiants de cellule sont ceux du LCU (entiers signés) ; un identifiant de champion `0`
//! (cellules, ban du joueur) veut dire « aucun », comme dans la session. Les cartes sont des
//! `BTreeMap` : le JSON est déterministe. `ChampionId` et `Role` n'implémentent pas `Serialize` :
//! les champs qui les portent passent par les fonctions de [`wire`].

use std::collections::{BTreeMap, BTreeSet};

use ls_domain::{ChampionId, Role};
use serde::Serialize;

use crate::roles::RoleSource;

/// Un pick ou un ban de la session (`ChampionAction`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChampionAction {
    /// Champion visé.
    pub champion_id: ChampionId,
    /// Nom affiché du champion.
    pub champion_name: String,
    /// Cellule qui joue l'action.
    pub actor_cell_id: i64,
    /// `"pick"` ou `"ban"`.
    pub action_type: String,
    /// L'action est celle d'un allié.
    pub is_ally: bool,
    /// L'action est terminée.
    pub completed: bool,
}

/// Un emplacement d'équipe du champ select (`Cell`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Cell {
    /// Identifiant de cellule (`None` si la session n'en donne pas).
    pub cell_id: Option<i64>,
    /// Champion verrouillé (0 : aucun).
    pub champion_id: u32,
    /// Champion survolé, pas encore verrouillé (0 : aucun).
    pub hover_id: u32,
    /// Poste assigné par la file (alliés seulement).
    #[serde(serialize_with = "wire::opt_role")]
    pub position: Option<Role>,
    /// Skin choisi (0 : le skin de base).
    pub skin_id: u32,
}

/// Un échange de la session, avec l'autre joueur (`Swap`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Swap {
    /// `"pick_order"` ou `"position"`.
    pub kind: String,
    /// Identifiant de l'échange, renouvelé à chaque échange terminé.
    pub id: Option<i64>,
    /// Cellule de l'autre joueur.
    pub cell_id: Option<i64>,
    /// `AVAILABLE`, `SENT`, `RECEIVED` ou `INVALID`.
    pub state: String,
}

/// Un pick encore à venir dans la draft (`PickTurn`, défini dans `search.py` côté Python).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct PickTurn {
    /// Le pick est celui d'un allié.
    pub is_ally: bool,
    /// Le pick est celui du joueur local.
    pub is_local_player: bool,
}

/// État courant de la draft (`DraftState`).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct DraftState {
    /// Phase du minuteur (`BAN_PICK`, `FINALIZATION`…).
    pub phase: String,
    /// Picks alliés verrouillés, dans l'ordre des cellules.
    #[serde(serialize_with = "wire::ids")]
    pub ally_picks: Vec<ChampionId>,
    /// Picks ennemis verrouillés, dans l'ordre des cellules.
    #[serde(serialize_with = "wire::ids")]
    pub enemy_picks: Vec<ChampionId>,
    /// Bans alliés terminés, sans doublon.
    #[serde(serialize_with = "wire::ids")]
    pub ally_bans: Vec<ChampionId>,
    /// Bans ennemis terminés, sans doublon.
    #[serde(serialize_with = "wire::ids")]
    pub enemy_bans: Vec<ChampionId>,
    /// Première action non terminée.
    pub current_actor: Option<i64>,
    /// Cellules dont l'action est en cours (plusieurs en bans simultanés).
    pub acting_cells: BTreeSet<i64>,
    /// Cellule du joueur local.
    pub local_player_cell_id: Option<i64>,
    /// Poste assigné par la file, par cellule alliée.
    #[serde(serialize_with = "wire::roles_by_cell")]
    pub ally_positions: BTreeMap<i64, Role>,
    /// Poste inféré ou lu, par champion.
    #[serde(serialize_with = "wire::roles_by_champion")]
    pub inferred_roles: BTreeMap<ChampionId, Role>,
    /// Confiance du poste, dans [0, 1], par champion.
    #[serde(serialize_with = "wire::by_champion")]
    pub role_confidence: BTreeMap<ChampionId, f64>,
    /// Origine du poste, par champion.
    #[serde(serialize_with = "wire::by_champion")]
    pub role_source: BTreeMap<ChampionId, RoleSource>,
    /// Les picks encore à venir, dans l'ordre de la draft.
    pub remaining_picks: Vec<PickTurn>,
    /// Emplacements de l'équipe alliée.
    pub ally_cells: Vec<Cell>,
    /// Emplacements de l'équipe ennemie.
    pub enemy_cells: Vec<Cell>,
    /// Temps restant de la phase, en millisecondes.
    pub time_left_ms: Option<i64>,
    /// Durée totale de la phase, en millisecondes.
    pub time_total_ms: Option<i64>,
    /// Ban posé par le joueur local (0 : aucun).
    pub my_ban_id: u32,
    /// Ban seulement survolé par le joueur local (0 : aucun).
    pub my_ban_hover_id: u32,
    /// Rang de pick (1 à 10) de chaque cellule, dans l'ordre des actions.
    pub pick_order: BTreeMap<i64, u32>,
    /// Échanges que la session liste.
    pub swaps: Vec<Swap>,
}

impl DraftState {
    /// Tous les picks, alliés puis ennemis.
    #[must_use]
    pub fn all_picks(&self) -> Vec<ChampionId> {
        self.ally_picks
            .iter()
            .chain(&self.enemy_picks)
            .copied()
            .collect()
    }

    /// Tous les picks et bans : alliés, ennemis, bans alliés, bans ennemis.
    #[must_use]
    pub fn all_actions(&self) -> Vec<ChampionId> {
        self.all_picks()
            .into_iter()
            .chain(self.ally_bans.iter().copied())
            .chain(self.enemy_bans.iter().copied())
            .collect()
    }
}

/// Sérialisation des champs qui portent `ChampionId` ou `Role` : le JSON des sondes écrit des
/// entiers et les chaînes de poste du Python.
pub mod wire {
    use std::collections::BTreeMap;

    use ls_domain::{ChampionId, Role};
    use serde::{Serialize, Serializer};

    /// Liste d'identifiants de champions, en entiers.
    ///
    /// # Errors
    ///
    /// Erreur du sérialiseur.
    pub fn ids<S: Serializer>(ids: &[ChampionId], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(ids.iter().map(|id| id.0))
    }

    /// Poste facultatif, en chaîne (`null` sans poste).
    ///
    /// # Errors
    ///
    /// Erreur du sérialiseur.
    pub fn opt_role<S: Serializer>(role: &Option<Role>, serializer: S) -> Result<S::Ok, S::Error> {
        role.map(Role::as_str).serialize(serializer)
    }

    /// Postes par cellule.
    ///
    /// # Errors
    ///
    /// Erreur du sérialiseur.
    pub fn roles_by_cell<S: Serializer>(
        roles: &BTreeMap<i64, Role>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.collect_map(roles.iter().map(|(cell, role)| (cell, role.as_str())))
    }

    /// Postes par champion.
    ///
    /// # Errors
    ///
    /// Erreur du sérialiseur.
    pub fn roles_by_champion<S: Serializer>(
        roles: &BTreeMap<ChampionId, Role>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.collect_map(roles.iter().map(|(id, role)| (id.0, role.as_str())))
    }

    /// Valeurs sérialisables par champion.
    ///
    /// # Errors
    ///
    /// Erreur du sérialiseur.
    pub fn by_champion<V: Serialize, S: Serializer>(
        values: &BTreeMap<ChampionId, V>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.collect_map(values.iter().map(|(id, value)| (id.0, value)))
    }
}
