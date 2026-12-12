//! Réglages du client `LCU` et de la boucle du Live Coach (`DraftConfig` de `src/config_constants.py`,
//! `ClientConfig` de `src/config_client.py`, `WinprobConfig` de `src/config_winprob.py`). Même nom
//! sans le préfixe de la structure, même valeur ; l'origine est rappelée en tête de chaque commentaire.
//! Les durées sont en secondes (`f64`, comme le Python) : `Duration::from_secs_f64` côté appelant.

/// (`DraftConfig.POLL_INTERVAL`) Intervalle du tour de draft : 1 s, comme le Python (parité tour à
/// tour, SPEC-66 §2).
pub const POLL_INTERVAL_S: f64 = 1.0;

/// (`LCUClient.request_timeout_s`) Délai d'une requête vers le client, en secondes.
pub const REQUEST_TIMEOUT_S: f64 = 5.0;

/// (`WinprobConfig.SCOUT_REQUEST_TIMEOUT_S`) Délai d'une requête de l'éclaireur : ses historiques sont
/// plus lents (SPEC-33).
pub const SCOUT_REQUEST_TIMEOUT_S: f64 = 15.0;

/// (`DraftConfig.LCU_PROCESS_SCAN_ABSENT_TTL_S`) Sans lockfile, chercher le client parcourt tous les
/// processus (1 s de CPU, 2026-11-06) : un parcours vide est gardé ce délai pour tout le processus.
pub const PROCESS_SCAN_ABSENT_TTL_S: f64 = 30.0;

/// (`DraftConfig.PHASE_CREDENTIALS_RETRY_S`) Client fermé : au plus une recherche des identifiants par
/// délai.
pub const CREDENTIALS_RETRY_S: f64 = 10.0;

/// (`DraftConfig.TICK_SLOW_S`) Un tour plus long est écrit au journal avec ses étapes.
pub const TICK_SLOW_S: f64 = 3.0;

/// (`DraftConfig.TICK_ALERT_S`) Au-delà (trois requêtes au délai), la console alerte.
pub const TICK_ALERT_S: f64 = 15.0;

/// (`DraftConfig.TICK_STEP_MIN_S`) Durée minimale d'une étape pour figurer au journal d'un tour lent.
pub const TICK_STEP_MIN_S: f64 = 0.5;

/// (`DraftConfig.TICK_LOG_MAX_BYTES`) Taille du journal des tours avant rotation.
pub const TICK_LOG_MAX_BYTES: u64 = 1_000_000;

/// Nom du journal des tours, dans `<données>/logs/` (`baseline.py` le relit).
pub const TICK_LOG_FILENAME: &str = "draft_monitor_ticks.log";

/// (`DraftConfig.TICK_LOG_BACKUPS`) Fichiers de rotation du journal des tours gardés.
pub const TICK_LOG_BACKUPS: usize = 3;

/// (`DraftConfig.PHASE_POST_POLL_S`) Fin de partie : l'écran de fin et la notification de LP ne
/// répondent que tant que la phase dure, une lecture par seconde.
pub const PHASE_POST_POLL_S: f64 = 1.0;

/// (`DraftConfig.PHASE_STALE_S`) Sans confirmation de la phase depuis ce délai, elle est inconnue.
pub const PHASE_STALE_S: f64 = 10.0;

/// (`DraftConfig.PHASE_KINDS`) Phases du client (`GameflowPhase`) rangées par famille ; la famille
/// `post` est `OUTCOME_TRIGGER_PHASES`. Une phase absente est `unknown`.
pub const PHASE_KINDS: [(&str, &str); 10] = [
    ("None", "idle"),
    ("Lobby", "idle"),
    ("Matchmaking", "queue"),
    ("ReadyCheck", "queue"),
    ("ChampSelect", "draft"),
    ("GameStart", "game"),
    ("InProgress", "game"),
    ("Reconnect", "game"),
    ("FailedToLaunch", "error"),
    ("TerminatedInError", "error"),
];

/// (`DraftConfig.OUTCOME_TRIGGER_PHASES`) Phases de la famille `post` : après-partie.
pub const OUTCOME_TRIGGER_PHASES: [&str; 3] = ["WaitingForStats", "PreEndOfGame", "EndOfGame"];

/// (`DraftConfig.POST_GAME_RETRY_INTERVAL`) Une tentative d'après-partie (résultat, capture) toutes
/// les 5 s.
pub const POST_GAME_RETRY_INTERVAL_S: f64 = 5.0;

/// (`DraftConfig.POST_GAME_RETRY_WINDOW`) Fenêtre d'après-partie hors champ select : l'historique du
/// client a ~5 min de retard.
pub const POST_GAME_RETRY_WINDOW_S: f64 = 600.0;

/// (`DraftConfig.CHAMP_SELECT_EXIT_TICKS`) Sondages « hors champ select » de suite avant de vider
/// l'écran de draft : un appel qui échoue répond comme une sortie de draft.
pub const CHAMP_SELECT_EXIT_TICKS: u32 = 3;

/// (`DraftConfig.READY_CHECK_COOLDOWN` × 2,5) File acceptée mais encore proposée après ce délai : c'est
/// une autre partie trouvée, à accepter aussi.
pub const READY_CHECK_REACCEPT_S: f64 = 5.0;

/// Attente avant de relancer une tâche de la boucle qui a paniqué (SPEC-66 §3).
pub const TASK_RESTART_S: f64 = 5.0;

/// Événements gardés pour un abonné en retard ; au-delà, il perd les plus anciens.
pub const LIVE_EVENTS_CAPACITY: usize = 256;

/// (`ClientConfig.LCU_EVENT_PREFIXES`) Préfixes d'URI des événements `WebSocket` suivis.
pub const WS_EVENT_PREFIXES: [&str; 7] = [
    "/lol-gameflow",
    "/lol-lobby",
    "/lol-matchmaking",
    "/lol-champ-select",
    "/lol-chat",
    "/lol-end-of-game",
    "/lol-ranked",
];

/// (`ClientConfig.LCU_WS_SUBSCRIBE_EVENT`) Événement auquel le `WebSocket` s'abonne.
pub const WS_SUBSCRIBE_EVENT: &str = "OnJsonApiEvent";

/// (`ClientConfig.LCU_WS_BACKOFF_MIN_S`) Première attente avant une reconnexion.
pub const WS_BACKOFF_MIN_S: f64 = 1.0;

/// (`ClientConfig.LCU_WS_BACKOFF_MAX_S`) Attente maximale avant une reconnexion (doublement borné).
pub const WS_BACKOFF_MAX_S: f64 = 30.0;

/// (`ClientConfig.LCU_WS_STOP_TIMEOUT_S`) Délai de l'arrêt propre du `WebSocket`.
pub const WS_STOP_TIMEOUT_S: f64 = 5.0;

/// (`ClientConfig.INGAME_POLL_S`) Lecture de la Live Client API pendant la partie.
pub const INGAME_POLL_S: f64 = 1.0;

/// (`ClientConfig.INGAME_IDLE_POLL_S`) Lecture de la Live Client API hors partie.
pub const INGAME_IDLE_POLL_S: f64 = 5.0;

/// (`ClientConfig.INGAME_SAMPLE_S`) Pas de la série de win chance.
pub const INGAME_SAMPLE_S: f64 = 5.0;

/// (`ClientConfig.INGAME_MAX_POINTS`) Points gardés de la série (une heure).
pub const INGAME_MAX_POINTS: usize = 720;

/// (`ClientConfig.INGAME_GRACE_POLLS`) Lectures vides d'affilée avant de conclure que la partie est
/// finie.
pub const INGAME_GRACE_POLLS: u32 = 10;

/// (`ClientConfig.INGAME_LATE_START_S`) Premier point de la série au-delà duquel le début de la
/// partie n'est pas tracé.
pub const INGAME_LATE_START_S: f64 = 60.0;

/// (`winprob.live.URL`) Live Client API du jeu, certificat de la racine Riot.
pub const LIVE_URL: &str = "https://127.0.0.1:2999/liveclientdata/allgamedata";

/// (`winprob.live.fetch`, paramètre `timeout`) Délai d'une lecture de la Live Client API.
pub const LIVE_TIMEOUT_S: f64 = 2.0;
