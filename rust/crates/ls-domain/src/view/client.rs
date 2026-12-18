//! Écrans du groupe Client : Profil, Historique, Collection et Social (`profile_view`, `history_view`,
//! `game_view`, `champions_view`, `runes_view`, `items_view` et `social_view` de `src/client/profil.py`,
//! `historique.py`, `collection.py` et `social.py`). Les clés des dictionnaires du Python sont les noms des
//! champs. Ces écrans lisent le client `LoL` : fermé ou muet, ils rendent un état ([`Screen::State`]) à la
//! place de leur vue.

use serde::{Deserialize, Serialize};

/// Pourquoi un écran du client n'a rien à montrer (`lcu_state.html`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LcuState {
    /// Le client `LoL` est fermé.
    Closed,
    /// Le client ne répond pas à cette lecture, ou sa réponse n'a pas la forme attendue.
    Unavailable,
}

/// Un écran du groupe Client : sa vue, ou l'état du client qui l'empêche.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Screen<T> {
    /// La vue lue dans le client.
    Ready(T),
    /// Rien à montrer.
    State {
        /// Fermé ou indisponible.
        state: LcuState,
    },
}

impl<T> Screen<T> {
    /// Le client est fermé.
    #[must_use]
    pub fn closed() -> Self {
        Self::State {
            state: LcuState::Closed,
        }
    }

    /// Le client ne répond pas, ou pas comme prévu.
    #[must_use]
    pub fn unavailable() -> Self {
        Self::State {
            state: LcuState::Unavailable,
        }
    }
}

/// Le profil de l'invocateur : niveau, rangs, régalia et défis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileView {
    /// Nom de jeu.
    pub name: String,
    /// Mot-clic (sans le « # »).
    pub tag: String,
    /// Niveau.
    pub level: i64,
    /// Icône de profil, `/assets/profileicon/7048.png`.
    pub icon: String,
    /// Expérience du niveau en cours.
    pub xp: Xp,
    /// « Profil public » ou « Profil privé ».
    pub privacy: String,
    /// Une carte par file classée ; `None` si le client ne sert pas les rangs.
    pub queues: Option<Vec<ProfileQueue>>,
    /// Rang le plus élevé, saison précédente et emblème, `(libellé, valeur)` ; `None` si indisponible.
    pub regalia: Option<Vec<(String, String)>>,
    /// Les défis ; `None` si le client ne les sert pas.
    pub challenges: Option<Challenges>,
}

/// Progression vers le niveau suivant.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Xp {
    /// Pourcentage du niveau accompli.
    pub percent: i64,
    /// Expérience gagnée dans ce niveau : « 2 226 ».
    pub since: String,
    /// Expérience restante : « 3 456 ».
    pub until: String,
}

/// La carte d'une file classée du profil. Les clés `tier`, `lp` et `stats` manquent à une file sans rang,
/// comme dans le dictionnaire du Python ; `stops` et `color`, que le gabarit ne lit pas, ne sont pas portés.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileQueue {
    /// Nom de la file.
    pub name: String,
    /// Pas encore classé dans cette file.
    pub empty: bool,
    /// Palier et division : « Émeraude II ».
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier: Option<String>,
    /// Points de ligue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lp: Option<i64>,
    /// Victoires, défaites et taux de victoire, `(valeur, libellé)`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stats: Option<Vec<(String, String)>>,
    /// Série de promotion, plus haut rang atteint, ou raison de l'absence de rang.
    pub note: String,
    /// Teinte (H d'`OKLCH`) de la carte.
    pub hue: u32,
    /// Rotation de l'orbite, en degrés par tour.
    pub spin: i32,
}

/// Le résumé des défis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Challenges {
    /// Niveau global : « Diamant ».
    pub level: String,
    /// Points : « 19 265 ».
    pub score: String,
    /// Points avant le palier suivant.
    pub missing: String,
    /// Part des meilleurs joueurs, en pourcentage.
    pub percentile: String,
    /// Titre porté ; vide sans titre.
    pub title: String,
    /// Les catégories.
    pub categories: Vec<ChallengeCategory>,
    /// Les trois défis mis en avant.
    pub top: Vec<TopChallenge>,
}

/// La progression d'une catégorie de défis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChallengeCategory {
    /// Nom de la catégorie.
    pub name: String,
    /// Niveau atteint.
    pub level: String,
    /// Points obtenus.
    pub current: String,
    /// Points possibles.
    pub max: String,
    /// Part obtenue, en pourcentage.
    pub percent: i64,
}

/// Un défi mis en avant.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TopChallenge {
    /// Nom du défi.
    pub name: String,
    /// Description courte.
    pub text: String,
    /// Niveau atteint.
    pub level: String,
    /// Valeur courante.
    pub value: String,
    /// Seuil du niveau suivant ; `None` au niveau maximal.
    pub next: Option<String>,
    /// Part des meilleurs joueurs, en pourcentage.
    pub percentile: String,
}

/// La liste des dernières parties du compte, lue dans le client.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HistoryView {
    /// Aucune partie lisible.
    pub empty: bool,
    /// Les parties, de la plus récente à la plus ancienne.
    pub rows: Vec<HistoryRow>,
    /// « 20 parties · 11 V · 9 D ».
    pub summary: String,
    /// Parties aussi capturées par le Live Coach.
    pub captured: usize,
}

/// Une partie de la liste.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HistoryRow {
    /// Identifiant de la partie.
    pub game_id: i64,
    /// Adresse du détail de la partie.
    pub href: String,
    /// Victoire.
    pub win: bool,
    /// Champion du joueur.
    pub champion: String,
    /// Portrait ; `None` si Data Dragon ne le connaît pas.
    pub portrait: Option<String>,
    /// « 7 / 2 / 5 ».
    pub kda: String,
    /// « 212 (6,6/min) ».
    pub cs: String,
    /// Durée, `mm:ss`.
    pub duration: String,
    /// Nom de la file.
    pub queue: String,
    /// « 20 nov. ».
    pub date: String,
    /// « il y a 2 h ».
    pub ago: String,
    /// Aussi capturée par le Live Coach.
    pub captured: bool,
}

/// Le détail d'une partie : les deux équipes et leurs dix joueurs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HistoryGame {
    /// Identifiant de la partie.
    pub game_id: i64,
    /// « Victoire » ou « Défaite » ; `None` si le joueur n'est dans aucune équipe.
    pub result: Option<String>,
    /// Victoire du joueur.
    pub win: bool,
    /// Nom de la file.
    pub queue: String,
    /// Durée, `mm:ss`.
    pub duration: String,
    /// « 20 nov. ».
    pub date: String,
    /// « il y a 2 h ».
    pub ago: String,
    /// Aussi capturée par le Live Coach : sa page d'analyse est liée.
    pub captured: bool,
    /// Les deux équipes.
    pub teams: Vec<HistoryTeam>,
}

/// Une équipe de la partie.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HistoryTeam {
    /// « Équipe bleue ».
    pub name: String,
    /// Victoire de l'équipe.
    pub win: bool,
    /// Le joueur en fait partie.
    pub has_me: bool,
    /// Ses joueurs.
    pub players: Vec<HistoryPlayer>,
    /// Objectifs pris, `(nombre, libellé)`.
    pub objectives: Vec<(i64, String)>,
    /// Champions bannis.
    pub bans: Vec<HistoryBan>,
}

/// Un joueur de la partie.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HistoryPlayer {
    /// Le joueur du client.
    pub mine: bool,
    /// Nom de jeu.
    pub name: String,
    /// Mot-clic ; vide s'il n'y en a pas.
    pub tag: String,
    /// Champion.
    pub champion: String,
    /// Portrait ; `None` si Data Dragon ne le connaît pas.
    pub portrait: Option<String>,
    /// Niveau.
    pub level: i64,
    /// « 7 / 2 / 5 ».
    pub kda: String,
    /// Sbires et monstres tués.
    pub cs: i64,
    /// Sbires par minute : « 6,6 ».
    pub cs_min: String,
    /// Or gagné : « 11 987 ».
    pub gold: String,
    /// Dégâts aux champions : « 14 115 ».
    pub damage: String,
    /// Part des dégâts du plus gros de la partie, en pourcentage.
    pub damage_percent: i64,
    /// Score de vision.
    pub vision: i64,
    /// Objets finaux, trinket compris.
    pub build: Vec<i64>,
}

/// Un champion banni.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HistoryBan {
    /// Nom du champion.
    pub name: String,
    /// Portrait ; `None` si Data Dragon ne le connaît pas.
    pub portrait: Option<String>,
}

/// Un onglet ou un filtre de la collection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CollectionChip {
    /// Clé dans l'adresse.
    pub key: String,
    /// Libellé.
    pub label: String,
    /// Actif.
    pub active: bool,
}

/// Un onglet de la collection : champions, pages de runes ou sets d'objets (`view` du Python).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "view", rename_all = "lowercase", deny_unknown_fields)]
pub enum CollectionView {
    /// Les champions possédés.
    Champions {
        /// Les trois onglets.
        tabs: Vec<CollectionChip>,
        /// Classe filtrée (clé du client) ; `None` pour toutes.
        role: Option<String>,
        /// Les classes proposées.
        roles: Vec<CollectionChip>,
        /// « 12 champions sur 166 possédés ».
        summary: String,
        /// Les champions, par ordre alphabétique.
        champions: Vec<OwnedChampion>,
    },
    /// Les pages de runes.
    Runes {
        /// Les trois onglets.
        tabs: Vec<CollectionChip>,
        /// « 3 pages de runes ».
        summary: String,
        /// Les pages, l'active d'abord.
        pages: Vec<RunePageCard>,
    },
    /// Les sets d'objets.
    Objets {
        /// Les trois onglets.
        tabs: Vec<CollectionChip>,
        /// « 2 sets d'objets ».
        summary: String,
        /// Les sets du compte.
        sets: Vec<ItemSetCard>,
    },
}

/// Un champion possédé.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OwnedChampion {
    /// Nom.
    pub name: String,
    /// Portrait ; `None` si Data Dragon ne le connaît pas.
    pub portrait: Option<String>,
    /// Classes, en français.
    pub roles: Vec<String>,
    /// En rotation gratuite sans être possédé.
    pub free: bool,
}

/// Une page de runes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunePageCard {
    /// Nom de la page.
    pub name: String,
    /// Page active du client.
    pub active: bool,
    /// Page valide.
    pub valid: bool,
    /// Rune clé de voûte.
    pub keystone: String,
    /// Icône de la clé de voûte ; `None` si le chemin du client n'est pas reconnu.
    pub icon: Option<String>,
    /// Arbre principal.
    pub primary: String,
    /// Arbre secondaire.
    pub secondary: String,
    /// Dernière modification : « 20 nov. ».
    pub modified: String,
}

/// Un set d'objets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemSetCard {
    /// Titre.
    pub title: String,
    /// Champions associés.
    pub champions: Vec<SetChampion>,
    /// Blocs d'objets.
    pub blocks: Vec<SetBlock>,
    /// Objets du set, tous blocs confondus.
    pub count: usize,
}

/// Un champion associé à un set d'objets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetChampion {
    /// Nom.
    pub name: String,
    /// Portrait ; `None` si Data Dragon ne le connaît pas.
    pub portrait: Option<String>,
}

/// Un bloc d'un set d'objets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetBlock {
    /// Intitulé du bloc.
    #[serde(rename = "type")]
    pub kind: String,
    /// Identifiants des objets.
    pub items: Vec<i64>,
}

/// L'écran Social : profil de chat, amis par état, conversations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SocialView {
    /// Le joueur du client.
    pub me: SocialMe,
    /// « 12 amis · 3 connectés · 1 en partie ».
    pub summary: String,
    /// Amis en partie.
    pub in_game: Vec<Friend>,
    /// Amis connectés, hors partie.
    pub online: Vec<Friend>,
    /// Amis hors ligne.
    pub offline: Vec<Friend>,
    /// Conversations ouvertes.
    pub conversations: Vec<Conversation>,
    /// Messages non lus, toutes conversations confondues.
    pub unread: i64,
}

/// Le profil de chat du joueur.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SocialMe {
    /// Nom de jeu.
    pub name: String,
    /// Mot-clic ; vide s'il n'y en a pas.
    pub tag: String,
    /// Icône de profil ; `None` sans icône.
    pub icon: Option<String>,
    /// « En ligne ».
    pub status: String,
    /// Classe de la pastille : `ok`, `away`, `dnd`, `mobile` ou `off`.
    pub kind: String,
    /// Message de statut.
    pub message: String,
    /// Palier et division ; `None` sans rang.
    pub rank: Option<String>,
}

/// Un ami. `in_game` et `group`, que le gabarit ne lit pas, ne sont pas portés.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Friend {
    /// Nom de jeu.
    pub name: String,
    /// Mot-clic ; vide s'il n'y en a pas.
    pub tag: String,
    /// Icône de profil ; `None` sans icône.
    pub icon: Option<String>,
    /// « En ligne ».
    pub status: String,
    /// Classe de la pastille.
    pub kind: String,
    /// La partie en cours, le lobby, ou le message de statut.
    pub activity: String,
    /// Palier et division ; `None` sans rang.
    pub rank: Option<String>,
}

/// Une conversation du chat.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Conversation {
    /// Interlocuteur.
    pub name: String,
    /// Messages non lus.
    pub unread: i64,
    /// Conversation en sourdine.
    pub muted: bool,
    /// Dernier message, coupé à `SOCIAL_MESSAGE_CHARS` caractères.
    pub last: String,
}

/// Une file que le lobby peut ouvrir (`queue_choices` de `lobby.py`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueueChoice {
    /// Identifiant de la file dans le client.
    pub id: i64,
    /// Nom affiché.
    pub name: String,
    /// La file demande deux postes.
    pub positions: bool,
}

/// Les files d'une catégorie, triées par nom.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueueGroup {
    /// Titre de la catégorie.
    pub label: String,
    /// Ses files.
    pub queues: Vec<QueueChoice>,
}

/// Un membre du lobby.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(clippy::struct_excessive_bools, reason = "les clés de `_member`")]
pub struct LobbyMember {
    /// Nom d'invocateur ; « Inconnu » sans nom.
    pub name: String,
    /// Icône de profil, `/assets/profileicon/29.png`.
    pub icon: Option<String>,
    /// Niveau ; `None` sans niveau, 0 est lu comme absent par l'écran.
    pub level: Option<i64>,
    /// Chef du groupe.
    pub leader: bool,
    /// Prêt.
    pub ready: bool,
    /// Bot.
    pub bot: bool,
    /// C'est moi.
    pub mine: bool,
    /// Premier poste, libellé.
    pub first: String,
    /// Second poste, libellé.
    pub second: String,
}

/// Mes postes : les deux listes déroulantes de l'écran. Les options sont `LOBBY_POSITION_LABELS`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LobbyPositions {
    /// La file demande des postes.
    pub shown: bool,
    /// Code du premier choix ; vide sans choix.
    pub first: String,
    /// Code du second choix.
    pub second: String,
    /// Les choix se modifient (en lobby, hors recherche).
    pub editable: bool,
}

/// La recherche de partie en cours. `state`, `elapsed` et `estimated`, que l'écran ne lit pas, ne sont pas
/// portés.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LobbySearch {
    /// Messages d'erreur du client.
    pub errors: Vec<String>,
    /// Temps écoulé, `m:ss`.
    pub elapsed_text: String,
    /// Estimation du client, `m:ss` ; `None` sans estimation.
    pub estimated_text: Option<String>,
}

/// Hors lobby : les files qu'on peut ouvrir.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LobbyIdle {
    /// Phase du client ; `None` si le client n'en donne pas.
    pub phase: Option<String>,
    /// Les files proposées, par catégorie.
    pub choices: Vec<QueueGroup>,
    /// Toujours faux ici.
    pub in_lobby: bool,
    /// Un lobby peut s'ouvrir dans cette phase.
    pub can_create: bool,
}

/// Dans un lobby : sa file, ses membres, mes postes et la recherche.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(clippy::struct_excessive_bools, reason = "les clés de `lobby_view`")]
pub struct LobbyOpen {
    /// Phase du client.
    pub phase: Option<String>,
    /// Les files proposées, par catégorie.
    pub choices: Vec<QueueGroup>,
    /// Toujours vrai ici.
    pub in_lobby: bool,
    /// Un lobby peut s'ouvrir dans cette phase.
    pub can_create: bool,
    /// Nom de la file du lobby.
    pub queue: String,
    /// Les membres.
    pub members: Vec<LobbyMember>,
    /// Places libres.
    pub free_slots: i64,
    /// Mes postes.
    pub positions: LobbyPositions,
    /// Je suis le chef du groupe.
    pub leader: bool,
    /// Codes de restriction du lobby.
    pub restrictions: Vec<String>,
    /// Une recherche est en cours.
    pub searching: bool,
    /// Je peux quitter le lobby.
    pub can_leave: bool,
    /// Je peux lancer la recherche.
    pub can_start: bool,
    /// La recherche en cours ; `None` hors recherche.
    pub search: Option<LobbySearch>,
}

/// L'écran Lobby : hors lobby ou dans un lobby.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum LobbyView {
    /// Dans un lobby.
    Open(Box<LobbyOpen>),
    /// Hors lobby.
    Idle(LobbyIdle),
}
