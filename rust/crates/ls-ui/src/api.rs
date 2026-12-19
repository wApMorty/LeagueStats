//! Une fonction typée par commande de l'application : les écrans n'appellent que ce module.

use ls_domain::ddragon::parse_asset_path;
use ls_domain::view::{
    AxesView, CalibrationView, ClientStatus, CollectionView, DataView, FoundState, GamePage,
    GamesView, GrimoireView, HistoryGame, HistoryView, HomeView, IngameView, LoadoutPages,
    LoadoutPlan, LobbyView, LpGain, MetaAside, MetaView, PlanCard, PlanSheet, PlanView, PlansView,
    PoolTreeView, PoolView, ProfileView, ProgressionView, QueueState, RankView, Refusal, RunePage,
    RunesPayload, Screen, SendOutcome, SocialView, StageView, StrategiesView,
};
use serde_json::json;

use crate::backend::{Backend, Current};

/// Phase de jeu et état du client `LoL`.
///
/// # Errors
///
/// [`Refusal`] si l'application ne répond pas.
pub async fn client_status() -> Result<ClientStatus, Refusal> {
    Current::invoke("client_status", &()).await
}

/// Appelle `on` à chaque changement de phase du client, **une seule fois pour toute la page** : à
/// n'appeler que depuis la racine.
pub fn on_phase(on: impl Fn(ClientStatus) + 'static) {
    Current::listen("phase", on);
}

/// Appelle `on` avec l'adresse de chaque ressource du client `LoL` qui change, **une seule fois pour
/// toute la page** : à n'appeler que depuis la racine.
pub fn on_lcu(on: impl Fn(String) + 'static) {
    Current::listen("lcu", on);
}

/// Appelle `on` à chaque nouvelle vue de l'écran « En partie » (partie, analyse de la draft ou forme des
/// joueurs qui change), **une seule fois pour toute la page** : à n'appeler que depuis la racine.
pub fn on_ingame(on: impl Fn(IngameView) + 'static) {
    Current::listen("ingame", on);
}

/// La file d'attente de la barre de titre : lancer, ou la recherche en cours.
///
/// # Errors
///
/// [`Refusal`] si l'application ne répond pas.
pub async fn queue_state() -> Result<QueueState, Refusal> {
    Current::invoke("queue", &()).await
}

/// Lance la recherche de partie du lobby.
///
/// # Errors
///
/// [`Refusal`] hors lobby, hors chef du groupe, ou si la recherche est déjà lancée.
pub async fn queue_start() -> Result<(), Refusal> {
    Current::invoke("queue_start", &()).await
}

/// Annule la recherche de partie en cours.
///
/// # Errors
///
/// [`Refusal`] hors recherche : jamais pendant une partie trouvée.
pub async fn queue_cancel() -> Result<(), Refusal> {
    Current::invoke("queue_cancel", &()).await
}

/// La phase du client et, pendant la partie trouvée, ce qu'il reste pour répondre.
///
/// # Errors
///
/// [`Refusal`] si l'application ne répond pas.
pub async fn found_state() -> Result<FoundState, Refusal> {
    Current::invoke("found", &()).await
}

/// Accepte (`accept`) ou refuse (`decline`) la partie trouvée.
///
/// # Errors
///
/// [`Refusal`] hors de la partie trouvée, ou si le client refuse la réponse.
pub async fn found_answer(name: &str) -> Result<(), Refusal> {
    Current::invoke("found_answer", &json!({ "name": name })).await
}

/// L'écran « En partie » : la partie, l'analyse de la draft, le plan de jeu.
///
/// # Errors
///
/// [`Refusal`] si l'application ne répond pas.
pub async fn ingame_view() -> Result<IngameView, Refusal> {
    Current::invoke("ingame", &()).await
}

/// L'overlay de win chance existe-t-il sur ce système ?
///
/// # Errors
///
/// [`Refusal`] si l'application ne répond pas.
pub async fn overlay_available() -> Result<bool, Refusal> {
    Current::invoke("overlay_available", &()).await
}

/// Ouvre l'overlay de win chance, ou le ferme s'il est ouvert.
///
/// # Errors
///
/// [`Refusal`] hors Windows, ou si la fenêtre ne peut pas être ouverte traversée par les clics.
pub async fn overlay_toggle() -> Result<(), Refusal> {
    Current::invoke("overlay_toggle", &()).await
}

/// Le réglage Motion (`systeme`, `complet` ou `reduit`).
///
/// # Errors
///
/// [`Refusal`] si l'application ne répond pas.
pub async fn get_motion() -> Result<String, Refusal> {
    Current::invoke("get_motion", &()).await
}

/// Mémorise le réglage Motion.
///
/// # Errors
///
/// [`Refusal`] si le mode est inconnu ou n'a pas pu être enregistré.
pub async fn set_motion(mode: &str) -> Result<(), Refusal> {
    Current::invoke("set_motion", &json!({ "mode": mode })).await
}

/// Réduit la fenêtre.
///
/// # Errors
///
/// [`Refusal`] si la fenêtre refuse.
pub async fn minimize() -> Result<(), Refusal> {
    Current::invoke("minimize", &()).await
}

/// « Agrandir » : la zone utile de l'écran, puis la taille d'avant.
///
/// # Errors
///
/// [`Refusal`] si la fenêtre refuse.
pub async fn toggle_maximize() -> Result<(), Refusal> {
    Current::invoke("toggle_maximize", &()).await
}

/// Ferme la fenêtre.
///
/// # Errors
///
/// [`Refusal`] si la fenêtre refuse.
pub async fn close() -> Result<(), Refusal> {
    Current::invoke("close", &()).await
}

/// Déplacement natif de la fenêtre, à l'appui dans la barre de titre.
///
/// # Errors
///
/// [`Refusal`] si la fenêtre refuse.
pub async fn start_dragging() -> Result<(), Refusal> {
    Current::invoke("start_dragging", &()).await
}

/// Redimensionnement natif depuis un bord (`n`, `s`, `e`, `w`) ou un coin (`ne`, `nw`, `se`, `sw`).
///
/// # Errors
///
/// [`Refusal`] si le bord est inconnu ou la fenêtre refuse.
pub async fn start_resize_dragging(edge: &str) -> Result<(), Refusal> {
    Current::invoke("start_resize_dragging", &json!({ "edge": edge })).await
}

/// L'accueil du coaching.
///
/// # Errors
///
/// [`Refusal`] si la base est illisible.
pub async fn home() -> Result<HomeView, Refusal> {
    Current::invoke("home", &()).await
}

/// Fixe un axe de travail (`origin` : `player` par défaut ; `reference` : `norm` par défaut) ; rend les
/// places d'axe à jour.
///
/// # Errors
///
/// [`Refusal`] si l'axe est invalide ou n'a pas pu être écrit.
pub async fn goal_set(
    metric: &str,
    role: &str,
    origin: Option<&str>,
    reference: Option<&str>,
) -> Result<AxesView, Refusal> {
    let args = json!({ "metric": metric, "role": role, "origin": origin, "reference": reference });
    Current::invoke("goal_set", &args).await
}

/// Clôt un axe actif ; rend les places d'axe à jour.
///
/// # Errors
///
/// [`Refusal`] si l'axe est inconnu ou déjà clos.
pub async fn goal_drop(goal_id: i64) -> Result<AxesView, Refusal> {
    Current::invoke("goal_drop", &json!({ "goalId": goal_id })).await
}

/// L'écran Données : l'état du run, le dernier passage, l'ELO du prochain scrape.
///
/// # Errors
///
/// [`Refusal`] si la base est illisible.
pub async fn data_status() -> Result<DataView, Refusal> {
    Current::invoke("data_status", &()).await
}

/// Lance une mise à jour des données ; sa progression arrive par l'événement `scrape`.
///
/// # Errors
///
/// [`Refusal`] pendant une draft, une partie ou un autre run.
pub async fn data_refresh() -> Result<DataView, Refusal> {
    Current::invoke("data_refresh", &()).await
}

/// Demande l'arrêt de la mise à jour : le référentiel reste inchangé.
///
/// # Errors
///
/// [`Refusal`] si aucune mise à jour ne tourne.
pub async fn data_stop() -> Result<(), Refusal> {
    Current::invoke("data_stop", &()).await
}

/// Choisit l'ELO du prochain scrape ; rend l'écran à jour.
///
/// # Errors
///
/// [`Refusal`] pendant un run, ou si l'ELO n'est pas proposé.
pub async fn data_elo(tier: &str) -> Result<DataView, Refusal> {
    Current::invoke("data_elo", &json!({ "tier": tier })).await
}

/// Appelle `on` à chaque progression de la mise à jour des données (changement d'étape, une fois par demi
/// seconde, fin du run), **une seule fois pour toute la page** : à n'appeler que depuis la racine.
pub fn on_scrape(on: impl Fn(DataView) + 'static) {
    Current::listen("scrape", on);
}

/// L'écran Pool : le pool `nom` (à défaut le pool par défaut) et la liste des pools.
///
/// # Errors
///
/// [`Refusal`] si la base est illisible.
pub async fn pool_view(nom: Option<&str>) -> Result<PoolView, Refusal> {
    Current::invoke("pool_view", &json!({ "nom": nom })).await
}

/// Édite les pools (`actif`, `role`, `creer`, `dupliquer`, `supprimer`, `ajouter`, `retirer`) ; rend
/// l'écran à jour, avec la note de l'édition ou son refus.
///
/// # Errors
///
/// [`Refusal`] si la base est illisible.
pub async fn pool_edit(action: &str, name: &str, arg: &str) -> Result<PoolView, Refusal> {
    let args = json!({ "action": action, "name": name, "arg": arg });
    Current::invoke("pool_edit", &args).await
}

/// L'arbre de décision du pool `nom`, chargé après l'écran.
///
/// # Errors
///
/// [`Refusal`] si le pool n'existe pas.
pub async fn pool_tree(nom: &str) -> Result<PoolTreeView, Refusal> {
    Current::invoke("pool_tree", &json!({ "nom": nom })).await
}

/// L'écran Stratégies : la stratégie `nom` ouverte (l'active à défaut) et la liste des stratégies.
///
/// # Errors
///
/// [`Refusal`] si la base est illisible.
pub async fn strategies_view(nom: Option<&str>) -> Result<StrategiesView, Refusal> {
    Current::invoke("strategies_view", &json!({ "nom": nom })).await
}

/// Agit sur une stratégie (`actif`, `dupliquer`, `modifier`, `supprimer`) ; `form` est le corps du
/// formulaire (`nom` de la copie, poids et `search`). Rend l'écran à jour, avec la note de l'action ou son
/// refus.
///
/// # Errors
///
/// [`Refusal`] si la base est illisible.
pub async fn strategy_edit(
    action: &str,
    name: &str,
    form: &impl serde::Serialize,
) -> Result<StrategiesView, Refusal> {
    let args = json!({ "action": action, "name": name, "form": form });
    Current::invoke("strategy_edit", &args).await
}

/// L'écran Plans de jeu : les fiches des champions du pool du poste `role` (à défaut le poste mémorisé).
///
/// # Errors
///
/// [`Refusal`] si la base est illisible.
pub async fn plans_view(role: Option<&str>) -> Result<PlansView, Refusal> {
    Current::invoke("plans_view", &json!({ "role": role })).await
}

/// Enregistre une fiche (`add` : l'ajout d'un matchup, qui ne remplace pas une fiche déjà saisie) et rend
/// sa carte, avec le motif d'une saisie refusée ; `None` : rien à ajouter.
///
/// # Errors
///
/// [`Refusal`] si la base est illisible ou ne s'écrit pas.
pub async fn plan_save(plan: &PlanSheet, add: bool) -> Result<Option<PlanCard>, Refusal> {
    Current::invoke("plan_save", &json!({ "plan": plan, "add": add })).await
}

/// L'écran Rang : les photos de rang du compte joué, par file.
///
/// # Errors
///
/// [`Refusal`] si la base est illisible.
pub async fn rank_view() -> Result<RankView, Refusal> {
    Current::invoke("rank_view", &()).await
}

/// L'écran Progression du poste `role` (le poste le plus joué à défaut).
///
/// # Errors
///
/// [`Refusal`] si la base est illisible.
pub async fn progression_view(role: Option<&str>) -> Result<ProgressionView, Refusal> {
    Current::invoke("progression_view", &json!({ "role": role })).await
}

/// L'écran Calibration de la version `version` du modèle (la version courante à défaut).
///
/// # Errors
///
/// [`Refusal`] si la base est illisible.
pub async fn calibration_view(version: Option<&str>) -> Result<CalibrationView, Refusal> {
    Current::invoke("calibration_view", &json!({ "version": version })).await
}

/// Applique le réglage proposé par la calibration, puis rend l'écran relu : refusé (phase, issues, intervalle),
/// la vue rendue dit pourquoi ; appliqué, elle garde la version affichée et porte le message.
///
/// # Errors
///
/// [`Refusal`] si la base est illisible.
pub async fn calibration_apply() -> Result<CalibrationView, Refusal> {
    Current::invoke("calibration_apply", &()).await
}

/// Le profil de l'invocateur lu dans le client `LoL`, ou l'état du client.
///
/// # Errors
///
/// [`Refusal`] si l'application ne répond pas.
pub async fn profile() -> Result<Screen<ProfileView>, Refusal> {
    Current::invoke("profile", &()).await
}

/// Les dernières parties du compte, lues dans le client `LoL`.
///
/// # Errors
///
/// [`Refusal`] si l'application ne répond pas.
pub async fn history() -> Result<Screen<HistoryView>, Refusal> {
    Current::invoke("history", &()).await
}

/// Le détail de la partie `game_id`, lu dans le client `LoL`.
///
/// # Errors
///
/// [`Refusal`] si l'application ne répond pas.
pub async fn history_game(game_id: i64) -> Result<Screen<HistoryGame>, Refusal> {
    Current::invoke("history_game", &json!({ "gameId": game_id })).await
}

/// L'onglet `view` de la collection (les champions à défaut) et, pour les champions, la classe `role`.
///
/// # Errors
///
/// [`Refusal`] si l'application ne répond pas.
pub async fn collection(
    view: Option<&str>,
    role: Option<&str>,
) -> Result<Screen<CollectionView>, Refusal> {
    Current::invoke("collection", &json!({ "view": view, "role": role })).await
}

/// Amis, statuts et conversations du client `LoL`.
///
/// # Errors
///
/// [`Refusal`] si l'application ne répond pas.
pub async fn social() -> Result<Screen<SocialView>, Refusal> {
    Current::invoke("social", &()).await
}

/// Le lobby du client `LoL` : sa file, ses membres et mes postes, ou les files qu'on peut ouvrir.
///
/// # Errors
///
/// [`Refusal`] si l'application ne répond pas.
pub async fn lobby() -> Result<Screen<LobbyView>, Refusal> {
    Current::invoke("lobby", &()).await
}

/// Ouvre un lobby pour la file `queue_id`.
///
/// # Errors
///
/// [`Refusal`] hors phase, ou pour une file qui n'est pas proposée ; rien n'est écrit.
pub async fn lobby_create(queue_id: i64) -> Result<(), Refusal> {
    Current::invoke("lobby_create", &json!({ "queueId": queue_id })).await
}

/// Quitte le lobby.
///
/// # Errors
///
/// [`Refusal`] hors lobby, ou pendant la recherche ; rien n'est écrit.
pub async fn lobby_leave() -> Result<(), Refusal> {
    Current::invoke("lobby_leave", &()).await
}

/// Écrit mes deux postes préférés (codes `TOP`, `JUNGLE`…).
///
/// # Errors
///
/// [`Refusal`] pour un poste inconnu ou deux postes identiques, hors lobby ou pour une file sans choix de
/// poste ; rien n'est écrit.
pub async fn lobby_positions(first: &str, second: &str) -> Result<(), Refusal> {
    Current::invoke(
        "lobby_positions",
        &json!({ "first": first, "second": second }),
    )
    .await
}

/// Les parties capturées du compte joué, de la plus récente à la plus ancienne (écran Parties).
///
/// # Errors
///
/// [`Refusal`] si la base est illisible.
pub async fn games_view() -> Result<GamesView, Refusal> {
    Current::invoke("games_view", &()).await
}

/// La page de la partie `game_id` ; `None` : la partie n'est pas dans les parties capturées.
///
/// # Errors
///
/// [`Refusal`] si la base est illisible ou si le brut de la partie ne se lit pas.
pub async fn game_page(game_id: i64) -> Result<Option<GamePage>, Refusal> {
    Current::invoke("game_page", &json!({ "gameId": game_id })).await
}

/// La revue de la dernière partie capturée ; `None` : aucune partie capturée.
///
/// # Errors
///
/// [`Refusal`] si la base est illisible ou si le brut de la partie ne se lit pas.
pub async fn postgame() -> Result<Option<GamePage>, Refusal> {
    Current::invoke("postgame", &()).await
}

/// L'encart LP de la partie `game_id` ; `None` : partie inconnue ou sans photo de rang.
///
/// # Errors
///
/// [`Refusal`] si la base est illisible.
pub async fn game_lp(game_id: i64) -> Result<Option<LpGain>, Refusal> {
    Current::invoke("game_lp", &json!({ "gameId": game_id })).await
}

/// La charge de `game_captured` et de `rank_captured`.
#[derive(serde::Deserialize)]
struct GameEvent {
    game_id: i64,
}

/// Appelle `on` avec l'identifiant de chaque partie qui vient d'être capturée, **une seule fois pour
/// toute la page** : à n'appeler que depuis la racine.
pub fn on_game_captured(on: impl Fn(i64) + 'static) {
    Current::listen("game_captured", move |event: GameEvent| on(event.game_id));
}

/// Appelle `on` avec l'identifiant de chaque partie dont la photo de rang vient d'être rangée, **une seule
/// fois pour toute la page** : à n'appeler que depuis la racine.
pub fn on_rank_captured(on: impl Fn(i64) + 'static) {
    Current::listen("rank_captured", move |event: GameEvent| on(event.game_id));
}

/// Supprime la fiche de matchup `champion` contre `opponent` au poste `role`.
///
/// # Errors
///
/// [`Refusal`] pour la fiche d'un champion, ou si la base ne s'écrit pas.
pub async fn plan_delete(champion: i64, role: &str, opponent: i64) -> Result<(), Refusal> {
    let args = json!({ "champion": champion, "role": role, "opponent": opponent });
    Current::invoke("plan_delete", &args).await
}

/// L'écran Méta du poste : le poste `poste` s'il est valide (il est alors mémorisé), sinon le poste
/// mémorisé.
///
/// # Errors
///
/// [`Refusal`] si la base est illisible.
pub async fn meta_view(poste: Option<&str>) -> Result<MetaView, Refusal> {
    Current::invoke("meta_view", &json!({ "poste": poste })).await
}

/// Génère un pool de `taille` champions pour le poste ; rend le panneau, avec le refus en note.
///
/// # Errors
///
/// [`Refusal`] si l'application ne répond pas.
pub async fn meta_generate(poste: &str, taille: &str, mode: &str) -> Result<MetaAside, Refusal> {
    let args = json!({ "poste": poste, "taille": taille, "mode": mode });
    Current::invoke("meta_generate", &args).await
}

/// Crée le pool généré et le désigne au poste ; rend le panneau.
///
/// # Errors
///
/// [`Refusal`] si l'application ne répond pas.
pub async fn meta_create(poste: &str, taille: &str, mode: &str) -> Result<MetaAside, Refusal> {
    let args = json!({ "poste": poste, "taille": taille, "mode": mode });
    Current::invoke("meta_create", &args).await
}

/// Exclut `champion` du générateur du poste, ou le rétablit (`retirer`) ; rend le panneau.
///
/// # Errors
///
/// [`Refusal`] si l'application ne répond pas.
pub async fn meta_exclude(
    poste: &str,
    taille: &str,
    mode: &str,
    champion: &str,
    retirer: bool,
) -> Result<MetaAside, Refusal> {
    let args = json!({
        "poste": poste, "taille": taille, "mode": mode, "champion": champion,
        "retirer": retirer.then_some("1"),
    });
    Current::invoke("meta_exclude", &args).await
}

/// Prend la suggestion : `entrant` remplace `sortant` dans le pool du poste ; rend le panneau.
///
/// # Errors
///
/// [`Refusal`] si l'application ne répond pas.
pub async fn meta_take(poste: &str, entrant: &str, sortant: &str) -> Result<MetaAside, Refusal> {
    let args = json!({ "poste": poste, "entrant": entrant, "sortant": sortant });
    Current::invoke("meta_take", &args).await
}

/// Passe la suggestion `entrant` jusqu'à la prochaine mise à jour ; rend le panneau.
///
/// # Errors
///
/// [`Refusal`] si l'application ne répond pas.
pub async fn meta_pass(poste: &str, entrant: &str) -> Result<MetaAside, Refusal> {
    let args = json!({ "poste": poste, "entrant": entrant });
    Current::invoke("meta_pass", &args).await
}

/// La scène de la draft en cours, avec ses animations d'entrée.
///
/// # Errors
///
/// [`Refusal`] si l'application ne répond pas.
pub async fn draft_view() -> Result<StageView, Refusal> {
    Current::invoke("draft_view", &()).await
}

/// Appelle `on` à chaque nouvelle scène de la draft (vide à la sortie du champ select), **une seule
/// fois pour toute la page** : à n'appeler que depuis la racine.
pub fn on_draft(on: impl Fn(StageView) + 'static) {
    Current::listen("draft", on);
}

/// Appelle `on` avec le texte de chaque alerte du Live Coach, **une seule fois pour toute la page** : à
/// n'appeler que depuis la racine.
pub fn on_alert(on: impl Fn(String) + 'static) {
    Current::listen("alert", on);
}

/// Le grimoire des champions de la draft en cours.
///
/// # Errors
///
/// [`Refusal`] si l'application ne répond pas.
pub async fn draft_grimoire() -> Result<GrimoireView, Refusal> {
    Current::invoke("draft_grimoire", &()).await
}

/// Survoler, verrouiller ou bannir (`hover`, `lock`, `hover_ban`, `ban`) un champion.
///
/// # Errors
///
/// [`Refusal`] hors phase, hors tour, ou si le champion n'est pas disponible : rien n'est écrit.
pub async fn draft_action(name: &str, champion_id: u32) -> Result<(), Refusal> {
    Current::invoke(
        "draft_action",
        &json!({ "name": name, "championId": champion_id }),
    )
    .await
}

/// Corrige le poste d'un champion, au prochain tour du Live Coach.
///
/// # Errors
///
/// [`Refusal`] si le poste est inconnu.
pub async fn set_role(champion_id: u32, lane: &str) -> Result<(), Refusal> {
    Current::invoke(
        "set_role",
        &json!({ "championId": champion_id, "lane": lane }),
    )
    .await
}

/// Choisit la stratégie active : mémorisée, et appliquée à la draft en cours.
///
/// # Errors
///
/// [`Refusal`] si la stratégie est inconnue ou n'a pas pu être enregistrée.
pub async fn set_strategy(name: &str) -> Result<(), Refusal> {
    Current::invoke("set_strategy", &json!({ "name": name })).await
}

/// Les arbres de runes, les fragments et les sorts de l'éditeur.
///
/// # Errors
///
/// [`Refusal`] si l'application ne répond pas.
pub async fn draft_runes() -> Result<RunesPayload, Refusal> {
    Current::invoke("draft_runes", &()).await
}

/// La page de runes, les sorts et les objets prévus pour ce champion.
///
/// # Errors
///
/// [`Refusal`] si l'application ne répond pas.
pub async fn draft_loadout(champion_id: u32) -> Result<LoadoutPlan, Refusal> {
    Current::invoke("draft_loadout", &json!({ "championId": champion_id })).await
}

/// Les pages `OneTricks` au choix pour ce champion.
///
/// # Errors
///
/// [`Refusal`] si l'application ne répond pas.
pub async fn draft_loadout_pages(champion_id: u32) -> Result<LoadoutPages, Refusal> {
    Current::invoke("draft_loadout_pages", &json!({ "championId": champion_id })).await
}

/// Le plan de jeu compact ; `None` : rien à montrer.
///
/// # Errors
///
/// [`Refusal`] si l'application ne répond pas.
pub async fn draft_plan(champion_id: u32) -> Result<Option<PlanView>, Refusal> {
    Current::invoke("draft_plan", &json!({ "championId": champion_id })).await
}

/// La page est modifiée à la main (`on`) ou rétablie : l'import du lock-in s'efface, ou reprend.
///
/// # Errors
///
/// [`Refusal`] si l'application ne répond pas.
pub async fn draft_loadout_manual(on: bool) -> Result<(), Refusal> {
    Current::invoke("draft_loadout_manual", &json!({ "on": on })).await
}

/// Écrit la page et les sorts dans le client `LoL`.
///
/// # Errors
///
/// [`Refusal`] si la page est incomplète ou invalide (rien n'est écrit), ou si le client refuse tout.
pub async fn draft_loadout_send(page: &RunePage, spells: [i64; 2]) -> Result<SendOutcome, Refusal> {
    let mut perks = vec![page.keystone];
    perks.extend(&page.rows);
    perks.extend(&page.subs);
    let args = json!({
        "primary": page.primary,
        "sub": page.sub,
        "perks": perks,
        "shards": page.shards,
        "spell1": spells[0],
        "spell2": spells[1],
    });
    Current::invoke("draft_loadout_send", &args).await
}

/// Choisit un skin possédé de mon champion verrouillé.
///
/// # Errors
///
/// [`Refusal`] si le skin n'est pas possédé ou si le client le refuse.
pub async fn draft_skin(skin_id: i64) -> Result<(), Refusal> {
    Current::invoke("draft_skin", &json!({ "skinId": skin_id })).await
}

/// Demande, annule, accepte ou refuse un échange (`pick_order` ou `position`) avec la cellule `cell_id`.
///
/// # Errors
///
/// [`Refusal`] si l'échange n'existe plus dans la session du client.
pub async fn draft_swap(kind: &str, action: &str, cell_id: i64) -> Result<(), Refusal> {
    let args = json!({ "kind": kind, "action": action, "cellId": cell_id });
    Current::invoke("draft_swap", &args).await
}

/// La draft vient d'être dessinée : l'application écrit le délai au journal, une fois par draft.
///
/// # Errors
///
/// [`Refusal`] si l'application ne répond pas.
pub async fn rendered() -> Result<(), Refusal> {
    Current::invoke("rendered", &()).await
}

/// Adresse d'une image désignée par une vue (`/assets/champion/Ahri.png`, comme le client Python) ;
/// une adresse que l'application ne sert pas reste telle quelle.
#[must_use]
pub fn image_url(path: &str) -> String {
    path.strip_prefix("/assets")
        .and_then(parse_asset_path)
        .map_or_else(|| path.to_owned(), |(kind, name)| asset_url(kind, name))
}

/// Adresse d'une image de Data Dragon, servie par le protocole `ddragon:` de l'application (cache
/// disque) ; en mode `demo`, celle du CDN.
#[cfg(not(feature = "demo"))]
#[must_use]
pub fn asset_url(kind: ls_domain::ddragon::Kind, name: &str) -> String {
    let origin = web_sys::window()
        .and_then(|window| window.location().origin().ok())
        .unwrap_or_default();
    format!(
        "{}{}",
        ddragon_origin(&origin),
        ls_domain::ddragon::asset_path(kind, name)
    )
}

/// Adresse d'une image de Data Dragon : en mode `demo`, celle du CDN.
#[cfg(feature = "demo")]
#[must_use]
pub fn asset_url(kind: ls_domain::ddragon::Kind, name: &str) -> String {
    format!(
        "{}/cdn/{}",
        ls_domain::config::DDRAGON_BASE_URL,
        kind.cdn_path(ls_domain::config::client::DEMO_DDRAGON_VERSION, name)
    )
}

/// Où Tauri sert le protocole `ddragon` : sous Windows, par `http://ddragon.localhost` (la page est
/// alors à `http://tauri.localhost`) ; ailleurs, par `ddragon://localhost`.
#[cfg_attr(
    feature = "demo",
    allow(dead_code, reason = "l'adresse du CDN remplace le protocole")
)]
fn ddragon_origin(page_origin: &str) -> &'static str {
    if page_origin.starts_with("http") {
        "http://ddragon.localhost"
    } else {
        "ddragon://localhost"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_adresse_que_l_application_ne_sert_pas_reste_telle_quelle() {
        // Le cas servi appelle `window`, absent de l'hôte : il est vu aux captures.
        for path in [
            "/assets/champion/../x.png",
            "/assets/inconnue/x.png",
            "https://ailleurs/x.png",
        ] {
            assert_eq!(image_url(path), path);
        }
    }

    #[test]
    fn le_protocole_suit_l_origine_de_la_page() {
        assert_eq!(
            ddragon_origin("http://tauri.localhost"),
            "http://ddragon.localhost"
        );
        assert_eq!(ddragon_origin("tauri://localhost"), "ddragon://localhost");
        assert_eq!(ddragon_origin(""), "ddragon://localhost");
    }
}
