//! Réglages du client `LeagueStats` (`ClientConfig` de `src/config_client.py`). Même nom, même valeur.
//! Les réglages de la lecture du client `LoL` et de la partie en cours sont dans [`super::lcu`].

/// Titre de la fenêtre.
pub const WINDOW_TITLE: &str = "LeagueStats";

/// Taille de la fenêtre à l'ouverture, en pixels logiques.
pub const WINDOW_SIZE: (f64, f64) = (1280.0, 800.0);

/// Taille minimale de la fenêtre, en pixels logiques.
pub const WINDOW_MIN_SIZE: (f64, f64) = (960.0, 600.0);

/// Fond de la fenêtre avant la première image (`#090b17`, équivalent de `--bg` du thème [`THEME_DEFAULT`]) :
/// évite l'éclair blanc.
pub const WINDOW_BACKGROUND: (u8, u8, u8) = (0x09, 0x0b, 0x17);

/// Modes du réglage Motion et leur libellé (`MOTION_MODES`, `MOTION_LABELS`).
pub const MOTION_MODES: [(&str, &str); 3] = [
    ("systeme", "Système"),
    ("complet", "Complet"),
    ("reduit", "Réduit"),
];

/// Mode Motion sans réglage enregistré.
pub const MOTION_DEFAULT: &str = "complet";

/// Thèmes du client et leur libellé (SPEC-70).
pub const THEMES: [(&str, &str); 2] = [("alchimie", "Alchimie"), ("cercle", "Cercle")];

/// Thème sans choix enregistré ; `ls-ui/index.html` le porte aussi (test de `theme_logic.rs`).
pub const THEME_DEFAULT: &str = "cercle";

/// Clé du `localStorage` qui garde le choix, lue par `theme.js`.
pub const THEME_KEY: &str = "theme";

/// Langue des données de Data Dragon.
pub const DDRAGON_LOCALE: &str = "fr_FR";

/// Nom du dossier du cache d'images, à côté de la base (`ASSETS_DIR`).
pub const ASSETS_DIRNAME: &str = "client_assets";

/// Version de Data Dragon du mode `demo`, dont les images viennent du CDN : figée pour que les captures
/// ne changent pas d'un patch à l'autre.
pub const DEMO_DDRAGON_VERSION: &str = "16.24.1";

/// Délai d'un téléchargement de Data Dragon, en secondes.
pub const ASSETS_TIMEOUT_S: f64 = 10.0;

/// Durée de garde de `versions.json`, en secondes.
pub const ASSETS_VERSIONS_TTL_S: f64 = 86_400.0;

/// Délai avant de retenter un téléchargement échoué, en secondes.
pub const ASSETS_RETRY_S: f64 = 300.0;

/// Durée de garde d'une image par la page, en secondes.
pub const ASSETS_BROWSER_CACHE_S: u32 = 86_400;

/// Recommandations de pick affichées.
pub const DRAFT_REC_COUNT: usize = 4;

/// Taille de référence de l'écran de draft, mis à l'échelle en dessous.
pub const DRAFT_STAGE_SIZE: (u32, u32) = (1920, 950);

/// Durée de garde des skins du champion verrouillé, en secondes.
pub const SKINS_TTL_S: f64 = 60.0;

/// Braises montantes par image (`EMBER_RATE` de `shell.js`).
pub const EMBER_RATE: f64 = 0.35;

/// Transition de page : durée d'assombrissement du contenu, en ms.
pub const TRANSITION_DARKEN_MS: u32 = 560;

/// Transition de page : le cercle implose, la page est remplacée, en ms.
pub const TRANSITION_SWAP_MS: u32 = 860;

/// Transition de page : ouverture de la nouvelle page, en ms.
pub const TRANSITION_OPEN_MS: u32 = 820;

/// Transition de page : glissement de la navigation à la sortie de la draft, en ms.
pub const TRANSITION_SLIDE_MS: u32 = 520;

/// Transition de page : runes qui convergent.
pub const TRANSITION_RUNES: u32 = 44;

/// Largeur de la navigation, en pixels (`--nav-w` de `style.css`).
pub const NAV_WIDTH_PX: u32 = 220;

/// Secondes laissées pour répondre à la partie trouvée.
pub const FOUND_SECONDS: f64 = 10.0;

/// Une fois acceptée, la partie trouvée reste à l'écran au plus ce délai si la phase n'avance pas, en
/// secondes.
pub const FOUND_HOLD_MAX_S: f64 = 30.0;

/// Attente du chargement de la draft sous la partie trouvée, en secondes.
pub const FOUND_ENTER_WAIT_S: f64 = 1.5;

/// Relecture de secours de la file et de la partie trouvée, en ms (`POLL_MS` de `found.js` et `file.js`).
pub const QUEUE_POLL_MS: u32 = 4000;

/// Files suivies par la carte de rang, et leur nom.
pub const RANK_QUEUE_NAMES: [(&str, &str); 2] = [
    ("RANKED_SOLO_5x5", "Classée solo/duo"),
    ("RANKED_FLEX_SR", "Classée flexible"),
];

/// Photos de rang en dessous desquelles une file n'a pas de courbe.
pub const RANK_MIN_PHOTOS: usize = 2;

/// Fenêtre de la variation de LP, en jours.
pub const RANK_DELTA_DAYS: i64 = 30;

/// Taille de la courbe de rang de l'accueil.
pub const RANK_SPARK_SIZE: (f64, f64) = (392.0, 70.0);

/// Paliers : code, nom, teinte (H d'`OKLCH`) (`TIER_NAMES`, `TIER_HUES`).
pub const TIERS: [(&str, &str, u32); 10] = [
    ("IRON", "Fer", 40),
    ("BRONZE", "Bronze", 55),
    ("SILVER", "Argent", 230),
    ("GOLD", "Or", 85),
    ("PLATINUM", "Platine", 215),
    ("EMERALD", "Émeraude", 155),
    ("DIAMOND", "Diamant", 250),
    ("MASTER", "Maître", 310),
    ("GRANDMASTER", "Grand Maître", 20),
    ("CHALLENGER", "Challenger", 195),
];

/// Taille de la courbe de win chance de l'écran « En partie ».
pub const INGAME_CURVE_SIZE: (f64, f64) = (736.0, 220.0);

/// Marges d'une courbe de partie : gauche, haut, droite, bas.
pub const GAME_CURVE_MARGIN: (f64, f64, f64, f64) = (70.0, 50.0, 34.0, 60.0);

/// Objectifs marqués au plus sur la courbe d'une partie (les derniers).
pub const GAME_MARKS: usize = 10;

/// Objectifs marqués sur la courbe d'une partie : famille de la Live Client API, couleur (`KIND_COLORS`
/// de `review.py`) et libellé du repère (`MARK_LABEL`).
pub const GAME_MARK_KINDS: [(&str, &str, &str); 5] = [
    ("dragon", "oklch(0.76 0.18 45)", "Dragon"),
    ("herald", "oklch(0.76 0.15 230)", "Héraut"),
    ("baron", "oklch(0.74 0.22 310)", "Nashor"),
    ("turret", "oklch(0.88 0.14 85)", "Tour"),
    ("inhibitor", "oklch(0.86 0.15 110)", "Inhib."),
];

/// Couleur du repère d'un objectif adverse (`COST_COLOR`).
pub const GAME_COST_COLOR: &str = "var(--rose)";

/// Dégradé de la courbe de win chance, de gauche à droite (`CURVE_STOPS`).
pub const GAME_CURVE_STOPS: [&str; 4] = [
    "var(--blue)",
    "var(--violet)",
    "var(--mint)",
    "oklch(0.9 0.14 95)",
];

/// Nom affiché de chaque file de jeu (`GAME_QUEUE_NAMES`).
pub const GAME_QUEUE_NAMES: [(i64, &str); 8] = [
    (400, "Normale (draft)"),
    (420, "Classée solo/duo"),
    (430, "Normale (à l'aveugle)"),
    (440, "Classée flexible"),
    (450, "ARAM"),
    (480, "Partie rapide"),
    (700, "Clash"),
    (1700, "Arena"),
];

/// (`WinProbConfig.SCOUT_BADGE_WINDOW`) Fenêtre de parties de la pastille de forme d'un champion.
pub const SCOUT_BADGE_WINDOW: usize = 10;

/// (`WinProbConfig.SCOUT_MIN_IMPACT_GAMES`) Parties à impact lu à partir desquelles la pastille affiche
/// le ΔP moyen plutôt que le taux de victoire.
pub const SCOUT_MIN_IMPACT_GAMES: usize = 3;

/// (`WinProbConfig.SCOUT_IMPACT_QUARTILES`) Premier et dernier quartiles mesurés du ΔP moyen : en deçà
/// la pastille est basse, au-delà haute.
pub const SCOUT_IMPACT_QUARTILES: (f64, f64) = (-3.8, 4.0);

/// Pas des repères de temps d'une courbe de partie, en minutes.
pub const GAME_CURVE_X_STEP_MIN: u32 = 5;

/// Parties listées par l'écran Parties (`PARTIES_LIMIT`).
pub const PARTIES_LIMIT: i64 = 50;

/// Taille de la courbe de win chance de la page d'une partie (`GAME_CURVE_SIZE`).
pub const GAME_CURVE_SIZE: (f64, f64) = (1124.0, 430.0);

/// Lignes des listes « les plus coûteux » et « les plus rentables » de la page d'une partie (`GAME_TOP`).
pub const GAME_TOP: usize = 3;

/// Couleur du repère d'un événement qui rapporte : famille d'événement et couleur (`KIND_COLORS` de
/// `review.py`) ; un événement qui coûte est toujours de `GAME_COST_COLOR`.
pub const GAME_EVENT_COLORS: [(&str, &str); 8] = [
    ("baron", "oklch(0.74 0.22 310)"),
    ("tower", "oklch(0.88 0.14 85)"),
    ("dragon", "oklch(0.76 0.18 45)"),
    ("elder", "oklch(0.76 0.18 45)"),
    ("grubs", "oklch(0.72 0.2 290)"),
    ("herald", "oklch(0.76 0.15 230)"),
    ("inhibitor", "oklch(0.86 0.15 110)"),
    ("kill", "oklch(0.82 0.14 160)"),
];

/// Libellé court d'une famille d'événement sur la courbe d'une partie (`SHORT` de `review.py`) ; les
/// autres prennent leur libellé de rapport, première lettre en capitale.
pub const GAME_EVENT_SHORT: [(&str, &str); 4] = [
    ("tower", "Tour"),
    ("inhibitor", "Inhib."),
    ("grubs", "Larves"),
    ("elder", "Ancien"),
];

/// Libellé d'un bâtiment perdu (`LOST` de `review.py`).
pub const GAME_EVENT_LOST: [(&str, &str); 2] =
    [("tower", "Tour perdue"), ("inhibitor", "Inhibiteur perdu")];

/// Champions nommés dans la ligne « Postes corrigés », le reste en « et N autres » (SPEC-27).
pub const REALITY_NAMED_MAX: usize = 2;

/// Pastille de phase : libellé de chaque famille de phase ; l'inconnue en dernier.
pub const PHASE_LABELS: [(&str, &str); 8] = [
    ("idle", "Hors partie"),
    ("queue", "En file"),
    ("draft", "Champion select"),
    ("game", "En partie"),
    ("post", "Fin de partie"),
    ("closed", "Client LoL fermé"),
    ("error", "Erreur de partie"),
    ("unknown", "Phase inconnue"),
];

/// (`WinprobConfig.OVERLAY_X`, `OVERLAY_Y`) Position de l'overlay, en pixels logiques.
pub const OVERLAY_POSITION: (f64, f64) = (20.0, 120.0);

/// (`WinprobConfig.OVERLAY_FONT_SIZE`) Taille du texte de l'overlay, en points.
pub const OVERLAY_FONT_SIZE: u32 = 20;

/// Taille de la fenêtre de l'overlay, en pixels logiques : juste assez large pour sa ligne de texte.
pub const OVERLAY_SIZE: (f64, f64) = (500.0, 44.0);

/// Journal de l'application, dans `logs/` à côté de la base ; recommencé à chaque lancement.
pub const APP_LOG_FILENAME: &str = "leaguestats.log";

/// Libellé court de chaque poste (`ROLE_LABELS` de `draft_view.py`).
pub const ROLE_LABELS: [(&str, &str); 5] = [
    ("top", "Top"),
    ("jungle", "Jungle"),
    ("middle", "Mid"),
    ("bottom", "Bot"),
    ("support", "Support"),
];

/// (`BLINDABILITE_BIN_PP`) Largeur d'une colonne de l'histogramme de la Méta du poste, en points de winrate.
pub const BLINDABILITE_BIN_PP: f64 = 0.1;

/// (`BLINDABILITE_MAX_PP`) Borne de l'axe de l'histogramme de la Méta du poste, en points de winrate.
pub const BLINDABILITE_MAX_PP: f64 = 1.0;

/// Carte d'échange de la Méta du poste : durée de l'animation de sortie, en ms.
pub const POOL_SWIPE_EXIT_MS: u64 = 220;

/// Carte d'échange : distance de sortie, en largeurs de fenêtre.
pub const POOL_SWIPE_EXIT_VW: i32 = 120;

/// Carte d'échange : inclinaison de sortie, en degrés.
pub const POOL_SWIPE_EXIT_DEG: i32 = 18;

/// Carte d'échange : un degré d'inclinaison par ce nombre de pixels glissés.
pub const POOL_SWIPE_TILT_PX: f64 = 20.0;

/// Écran Pool : libellé de chaque poste, dans l'ordre de l'écran (`ROLE_LABELS` de `pools.py`, qui dit
/// « ADC » là où la draft dit « Bot »).
pub const POOL_ROLE_LABELS: [(&str, &str); 5] = [
    ("top", "Top"),
    ("jungle", "Jungle"),
    ("middle", "Mid"),
    ("bottom", "ADC"),
    ("support", "Support"),
];

/// Écran Plans de jeu : les priorités d'une fiche, valeur enregistrée et libellé (`PRIO_LABELS` de
/// `repositories/game_plans.py`).
pub const PLAN_PRIOS: [(&str, &str); 3] = [("moi", "Moi"), ("lui", "Lui"), ("egal", "Égal")];

/// Écran Plans de jeu : les plans de vagues d'une fiche, valeur enregistrée et libellé (`WAVE_LABELS`).
pub const PLAN_WAVES: [(&str, &str); 6] = [
    ("crash_2", "Crash vague 2"),
    ("crash_3", "Crash vague 3"),
    ("crash_5", "Crash vague 5"),
    ("slow_push", "Slow push"),
    ("freeze", "Freeze"),
    ("let_push", "Laisser pousser"),
];

/// Écran Données : au plus une émission de l'événement `scrape` par ce délai, en ms (hors changement
/// d'étape et fin de run).
pub const DATA_EMIT_MS: u64 = 500;

/// Écran Données : pages lues avant d'estimer le temps restant (`DONNEES_ETA_MIN_PAGES`).
pub const DONNEES_ETA_MIN_PAGES: usize = 5;

/// ELO du scrape proposés sur l'écran Données : valeur du paramètre `tier=` de `Lolalytics`, libellé
/// (`SCRAPE_TIERS`).
pub const SCRAPE_TIERS: [(&str, &str); 9] = [
    ("all", "Tous les rangs"),
    ("gold_plus", "Or+"),
    ("platinum_plus", "Platine+"),
    ("emerald_plus", "Émeraude+"),
    ("diamond_plus", "Diamant+"),
    ("d2_plus", "Diamant 2+"),
    ("master_plus", "Maître+"),
    ("grandmaster_plus", "Grand Maître+"),
    ("challenger", "Challenger"),
];

/// Mois abrégés d'une date (`FR_MONTHS` de `data.py`).
pub const FR_MONTHS: [&str; 12] = [
    "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.",
    "déc.",
];

/// Teinte (H d'`OKLCH`) de la carte de chaque file (`QUEUE_STYLE[file]["hue"]` de `data.py`).
pub const RANK_QUEUE_HUES: [(&str, u32); 2] = [("RANKED_SOLO_5x5", 160), ("RANKED_FLEX_SR", 290)];

/// Accueil : teinte de chaque place d'axe, violet puis bleu (`GOAL_HUES` de `home.py`).
pub const GOAL_HUES: [u32; 2] = [290, 230];

/// Accueil : origines d'un axe acceptées (`ORIGINS` de `home.py`).
pub const GOAL_ORIGINS: [&str; 2] = ["proposed", "player"];

/// Accueil : références d'un axe acceptées (`REFERENCES` de `home.py`).
pub const GOAL_REFERENCES: [&str; 2] = ["norm", "objective"];

/// Accueil : libellé de l'origine d'un axe (`ORIGIN_LABELS` de `home.py`).
pub const GOAL_ORIGIN_LABELS: [(&str, &str); 2] = [
    ("proposed", "proposé par le coach"),
    ("player", "fixé par toi"),
];

/// Accueil : parties à partir desquelles une ligne de tableau affiche son taux de victoires
/// (`RESULTS_MIN_RATE_GAMES` de `home.py`) : deux moitiés de `MIN_TREND_SAMPLE` parties.
pub const RESULTS_MIN_RATE_GAMES: usize = 2 * super::coaching::MIN_TREND_SAMPLE;

/// Branches du pentacle de rayon 190 (pointe haute, puis dans le sens horaire), centre à (260, 260)
/// (`STAR` de `draft_view.py`).
pub const DRAFT_STAR: [(f64, f64); 5] = [
    (0.0, -190.0),
    (180.7, -58.7),
    (111.7, 153.7),
    (-111.7, 153.7),
    (-180.7, -58.7),
];

/// Branches des alliés : moi à la pointe haute, les autres sur celles-ci (`ALLY_BRANCHES`).
pub const DRAFT_ALLY_BRANCHES: [usize; 4] = [4, 3, 2, 1];

/// Centre du pentacle et côté d'un portrait, en pixels (`CENTER`, `PORTRAIT`).
pub const DRAFT_CENTER: f64 = 260.0;
/// Côté d'un portrait du pentacle, en pixels.
pub const DRAFT_PORTRAIT: f64 = 92.0;

/// Teintes des cartes de pick (`REC_HUES`).
pub const DRAFT_REC_HUES: [&str; 4] = [
    "oklch(0.86 0.13 85)",
    "oklch(0.8 0.12 165)",
    "oklch(0.74 0.15 245)",
    "oklch(0.7 0.2 290)",
];

/// Teintes des cartes de ban (`BAN_HUES`).
pub const DRAFT_BAN_HUES: [&str; 4] = [
    "oklch(0.72 0.22 345)",
    "oklch(0.7 0.21 20)",
    "oklch(0.72 0.2 290)",
    "oklch(0.76 0.18 45)",
];

/// Termes de la ligne d'une carte, dans l'ordre d'affichage (`PART_LABELS`).
pub const DRAFT_PART_LABELS: [(&str, &str); 4] = [
    ("force", "force"),
    ("duel", "duel"),
    ("other", "hors lane"),
    ("synergy", "synergie"),
];

/// Titre de chaque phase de l'écran (`PHASE_TITLES`).
pub const DRAFT_PHASE_TITLES: [(&str, &str); 5] = [
    ("ban", "Phase de bans — choisis ton ban"),
    ("pick_turn", "Phase de picks — à toi de jouer"),
    ("pick_wait", "Phase de picks — en attente"),
    ("locked", "Verrouillé — en attente"),
    ("final", "Finalisation — runes et skin"),
];

/// Conseil de chaque phase de l'écran (`PHASE_ADVICE`).
pub const DRAFT_PHASE_ADVICE: [(&str, &str); 5] = [
    ("ban", "Bannis la menace la plus forte contre ton pool"),
    ("pick_turn", "C'est le moment de sécuriser votre champion !"),
    (
        "pick_wait",
        "Prépare ton pick : survole les recommandations",
    ),
    ("locked", "Finalisez runes, sorts et skin"),
    ("final", "Finalisez runes, sorts et skin"),
];

/// Puces de rôle du grimoire : clé, libellé, teinte (`ROLE_HUES` de `draft_grimoire.py`).
pub const GRIMOIRE_ROLE_HUES: [(&str, &str, u32); 6] = [
    ("all", "Tous", 70),
    ("top", "Top", 55),
    ("jungle", "Jungle", 150),
    ("middle", "Mid", 290),
    ("bottom", "Bot", 85),
    ("support", "Support", 230),
];

/// Un survol ou un clic de l'écran de draft prime sur ce que le client annonçait avant, en ms.
pub const DRAFT_HOLD_MS: f64 = 3000.0;

/// Durée de la jauge qui glisse vers sa nouvelle valeur, en ms.
pub const DRAFT_BALANCE_MS: f64 = 800.0;

/// Durée d'un message de refus, en ms.
pub const DRAFT_TOAST_MS: u32 = 3500;

/// Pas du chrono de la draft, en ms.
pub const DRAFT_TICK_MS: u32 = 250;

/// Durée de phase supposée quand le client n'en annonce pas, en ms.
pub const DRAFT_TIME_TOTAL_MS: f64 = 30_000.0;

/// Circonférence du cercle du chrono de la draft (rayon 28), longueur de son trait.
pub const DRAFT_TICK_RING: f64 = 175.93;

/// Délai d'une lecture des skins du client `LoL` avant la publication d'une scène de draft, en secondes :
/// un client lent ou muet laisse la scène partir sans skins (« client muet »).
pub const SKINS_TIMEOUT_S: f64 = 3.0;

/// (`game_plan_config.DUEL_GAP_LABELS`) Libellé de chaque écart du duel `OneTricks`, par métrique.
pub const DUEL_GAP_LABELS: [(&str, &str); 3] = [("gold", "Or"), ("cs", "CS"), ("xp", "XP")];

/// Durée d'entrée de la colonne loadout et de ses blocs, en ms (`render` de `runes.js`).
pub const LOADOUT_ENTER_MS: f64 = 600.0;

/// Délai avant le premier bloc de la colonne loadout, en ms.
pub const LOADOUT_ENTER_DELAY_MS: f64 = 200.0;

/// Écart d'entrée entre deux blocs de la colonne loadout, en ms.
pub const LOADOUT_ENTER_STEP_MS: f64 = 100.0;

/// Ouverture de l'éditeur de runes, en ms.
pub const EDITOR_OPEN_MS: f64 = 760.0;

/// Entrée d'une rune de l'éditeur, en ms.
pub const EDITOR_RUNE_MS: f64 = 480.0;

/// Délai avant la première rune de l'éditeur, en ms.
pub const EDITOR_RUNE_DELAY_MS: f64 = 240.0;

/// Écart d'entrée entre deux runes de l'éditeur, en ms.
pub const EDITOR_RUNE_STEP_MS: f64 = 18.0;

/// Entrée d'une carte de skin, en ms (`revealSkins` de `draft.js`).
pub const SKIN_REVEAL_MS: f64 = 560.0;

/// Délai avant la première carte de skin, en ms.
pub const SKIN_REVEAL_DELAY_MS: f64 = 200.0;

/// Écart d'entrée entre deux cartes de skin, en ms.
pub const SKIN_REVEAL_STEP_MS: f64 = 45.0;

/// Apparition de l'illustration du skin choisi, en ms.
pub const SKIN_SPLASH_MS: f64 = 900.0;

/// Poussée d'une barre `data-bar` depuis son pied, en ms (`coaching.js`).
pub const COACHING_BAR_MS: f64 = 700.0;

/// Entrée d'une ligne `data-row` par la gauche, en ms.
pub const COACHING_ROW_MS: f64 = 600.0;

/// Chute d'un événement `data-stack` sur la pile, en ms.
pub const COACHING_STACK_MS: f64 = 520.0;

/// Délai avant l'apposition du sceau de la revue, en ms.
pub const GAME_SEAL_DELAY_MS: u32 = 150;

/// Délai, après l'apposition du sceau, de la secousse de la page, en ms.
pub const GAME_SEAL_SHAKE_DELAY_MS: u32 = 440;

/// Écran Rang : parties de l'histogramme des LP (`RANK_BARS`).
pub const RANK_BARS: usize = 20;

/// Écran Rang : taille de la courbe de rang (`RANK_CHART_SIZE`).
pub const RANK_CHART_SIZE: (f64, f64) = (1124.0, 560.0);

/// Écran Rang : taille de l'histogramme des LP par partie (`RANK_BARS_SIZE`).
pub const RANK_BARS_SIZE: (f64, f64) = (1076.0, 120.0);

/// Écran Rang : graduations de l'axe des dates (`RANK_X_TICKS`).
pub const RANK_X_TICKS: usize = 5;

/// Écran Rang : habillage de chaque file, `(file, dégradé de la courbe, couleur, rotation de l'orbite)`
/// (`QUEUE_STYLE` de `data.py`) ; la teinte de la carte est dans [`RANK_QUEUE_HUES`].
pub const RANK_QUEUE_STYLE: [(&str, &[&str], &str, i32); 2] = [
    (
        "RANKED_SOLO_5x5",
        &["var(--blue)", "var(--mint)", "oklch(0.88 0.16 130)"],
        "var(--mint)",
        120,
    ),
    (
        "RANKED_FLEX_SR",
        &["var(--violet)", "var(--magenta)"],
        "var(--violet)",
        -120,
    ),
];

/// Écran Progression : parties de la moyenne glissante d'une tendance (`PROGRESSION_SPARK_WINDOW`).
pub const PROGRESSION_SPARK_WINDOW: usize = 10;

/// Écran Progression : dernières valeurs de la moyenne glissante tracées (`PROGRESSION_SPARK_POINTS`).
pub const PROGRESSION_SPARK_POINTS: usize = 16;

/// Écran Progression : taille de la tendance d'une métrique (`PROGRESSION_SPARK_SIZE`).
pub const PROGRESSION_SPARK_SIZE: (f64, f64) = (190.0, 40.0);

/// Écran Progression : échelle verticale de la tendance, en écarts-types (`PROGRESSION_Z_RANGE`).
pub const PROGRESSION_Z_RANGE: f64 = 2.0;

/// Écran Progression : teinte de la puce de chaque poste (`ROLE_HUES` de `data.py`).
pub const PROGRESSION_ROLE_HUES: [(&str, u32); 5] = [
    ("top", 55),
    ("jungle", 150),
    ("middle", 290),
    ("bottom", 85),
    ("support", 230),
];

/// Écran Progression : teinte de chaque ligne de la grille, reprise en boucle (`ROW_HUES` de `data.py`).
pub const PROGRESSION_ROW_HUES: [u32; 12] =
    [165, 230, 290, 345, 55, 85, 200, 120, 260, 20, 180, 310];

/// Écran Calibration : taille du diagramme de fiabilité (`CALIBRATION_CHART_SIZE`).
pub const CALIBRATION_CHART_SIZE: (f64, f64) = (620.0, 520.0);

/// Écran Profil : files dont le rang est montré (`PROFILE_QUEUES`).
pub const PROFILE_QUEUES: [&str; 2] = ["RANKED_SOLO_5x5", "RANKED_FLEX_SR"];

/// Écran Profil : nom de chaque catégorie de défis (`CHALLENGE_CATEGORIES`).
pub const CHALLENGE_CATEGORIES: [(&str, &str); 5] = [
    ("COLLECTION", "Collection"),
    ("TEAMWORK", "Esprit d'équipe"),
    ("EXPERTISE", "Expertise"),
    ("VETERANCY", "Ancienneté"),
    ("IMAGINATION", "Imagination"),
];

/// Écran Historique : parties demandées au client, qui en sert 20 au plus (`HISTORY_COUNT`).
pub const HISTORY_COUNT: u32 = 20;

/// Écran Social : longueur du dernier message affiché d'une conversation (`SOCIAL_MESSAGE_CHARS`).
pub const SOCIAL_MESSAGE_CHARS: usize = 80;

/// Écran Lobby : groupes de files proposés à l'ouverture d'un lobby (`LOBBY_QUEUE_GROUPS`).
pub const LOBBY_QUEUE_GROUPS: [&str; 2] = ["kSummonersRift", "kARAM"];

/// Écran Lobby : phases du client où l'on peut ouvrir un lobby (`LOBBY_CREATE_PHASES`).
pub const LOBBY_CREATE_PHASES: [&str; 2] = ["None", "Lobby"];

/// Écran Lobby : postes qu'on peut demander (`LOBBY_POSITIONS`).
pub const LOBBY_POSITIONS: [&str; 6] = ["TOP", "JUNGLE", "MIDDLE", "BOTTOM", "UTILITY", "FILL"];

/// Écran Lobby : libellé de chaque poste (`POSITION_LABELS` de `lobby.py`).
pub const LOBBY_POSITION_LABELS: [(&str, &str); 6] = [
    ("TOP", "Top"),
    ("JUNGLE", "Jungle"),
    ("MIDDLE", "Mid"),
    ("BOTTOM", "Bot"),
    ("UTILITY", "Support"),
    ("FILL", "Remplissage"),
];

/// Écran Lobby : catégorie de file du client et son titre (`CATEGORIES` de `lobby.py`).
pub const LOBBY_CATEGORIES: [(&str, &str); 2] =
    [("PvP", "Joueur contre joueur"), ("VersusAi", "Contre l'IA")];

/// Écran Lobby : relecture de secours, en ms (`POLL_MS` de `lobby.js`).
pub const LOBBY_POLL_MS: u32 = 10_000;

/// Banc `/_motion` : budget par image (60 Hz), en ms (`MOTION_BUDGET_MS`).
pub const MOTION_BUDGET_MS: f64 = 16.7;

/// Banc `/_motion` : durée d'une scène, en secondes (`MOTION_BENCH_SCENE_S`).
pub const MOTION_BENCH_SCENE_S: u32 = 3;
