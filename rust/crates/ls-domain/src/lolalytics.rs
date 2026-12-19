//! Pick rates d'une page de build `LoLalytics`, générale ou d'un duel : ce que `ls-scrape` décode et
//! que `ls-draft` lit pour la build de repli du Live Coach.

use crate::{ChampionId, Role};

/// Options d'une catégorie, chacune avec ses parties, dans l'ordre de la page. Une option jamais prise
/// n'y figure pas.
pub type Counts<K> = Vec<(K, i64)>;

/// Page de build décodée. Une part est un nombre de parties divisé par [`BuildStats::games`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildStats {
    /// Champion de la page.
    pub champion: ChampionId,
    /// Son poste.
    pub lane: Role,
    /// Adversaire de la page de duel ; `None` sur la page générale.
    pub versus: Option<ChampionId>,
    /// Parties de la page.
    pub games: i64,
    /// Runes prises dans l'arbre principal, keystones comprises.
    pub primary: Counts<i64>,
    /// Runes prises dans l'arbre secondaire.
    pub secondary: Counts<i64>,
    /// Fragments des rangées offensive et défensive.
    pub shards: Counts<i64>,
    /// Fragments de la rangée flexible, dont les identifiants recoupent les deux autres.
    pub flex_shards: Counts<i64>,
    /// Paires de sorts d'invocateur.
    pub spells: Counts<[i64; 2]>,
    /// Ordres de maximisation (« QEW »).
    pub skills: Counts<String>,
    /// Montées des 15 premiers niveaux, un chiffre par niveau (1 = Q … 4 = R).
    pub levels: Counts<String>,
    /// Objets de départ.
    pub starts: Counts<Vec<i64>>,
    /// Bottes, y compris le composant (1001) et l'absence de bottes (9999).
    pub boots: Counts<i64>,
    /// Objets terminés par rang d'achat, du 1er au 5e, hors bottes.
    pub items: [Counts<i64>; 5],
    /// Trois premiers achats, bottes comprises ; vide sur une page de duel.
    pub cores: Counts<Vec<i64>>,
}
