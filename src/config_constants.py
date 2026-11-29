"""
Configuration constants for LeagueStats Coach.
Centralized configuration for all hardcoded values across the application.
"""

from dataclasses import dataclass, field
from typing import Dict, Tuple

# SPEC-19 : constantes du coach de gameplay dans leur propre module (limite de
# 500 lignes), réexportées ici.
from .config_coaching import coaching_config  # noqa: F401

# SPEC-21 : constantes du client LeagueStats, même schéma.
from .config_client import client_config  # noqa: F401

# SPEC-04 B3: LCU `assignedPosition` values -> `lane` column values.
# The LCU calls the support role "utility"; LoLalytics (and the `lane`
# column) call it "support". An empty string means the queue doesn't
# assign roles (e.g. normal blind pick) and is intentionally absent here.
LCU_POSITION_TO_LANE: Dict[str, str] = {
    "top": "top",
    "jungle": "jungle",
    "middle": "middle",
    "bottom": "bottom",
    "utility": "support",
}


@dataclass
class ScrapingConfig:
    """Configuration for web scraping operations."""

    # Cookie acceptance - coordinates hardcoded (TO BE FIXED in Tâche #4)
    COOKIE_CLICK_X: int = 1661
    COOKIE_CLICK_Y: int = 853
    COOKIE_BUTTON_DELAY: float = 0.3

    # Page interaction delays
    PAGE_LOAD_DELAY: float = 2.0
    SCROLL_DELAY: float = 2.0

    # Cloudflare handling
    # How long to wait for the CF JS challenge to auto-resolve.
    # Set to 120s so the user has time to manually click "Verify" if CF shows
    # a Managed Challenge (CAPTCHA) instead of auto-resolving.
    CLOUDFLARE_WAIT_SECONDS: int = 120

    # Random delay ranges (replace fixed delays with ranges for anti-detection)
    PAGE_LOAD_DELAY_MIN: float = 1.5
    PAGE_LOAD_DELAY_MAX: float = 3.5
    SCROLL_DELAY_MIN: float = 1.5
    SCROLL_DELAY_MAX: float = 3.5

    # Scraping loop delays
    SCRAPING_DELAY_BETWEEN_CHAMPIONS: int = 1
    RETRY_ATTEMPTS: int = 3
    TIMEOUT: int = 30

    # Scroll position to trigger lazy-loading of the matchup/synergy section.
    # The section is at absolute Y ~2200. Scrolling to 1700 places it at
    # viewport Y ~500 (center of a 994px viewport), triggering IntersectionObserver.
    MATCHUP_SCROLL_Y: int = 1700

    # Scroll distance for horizontal matchup carousel
    MATCHUP_CAROUSEL_SCROLL_X: int = 460

    # Parallel scraping configuration
    DEFAULT_MAX_WORKERS: int = 5  # Optimal for i5-14600KF (20 threads, 50% usage)
    FIREFOX_STARTUP_DELAY: float = 1.0  # Minimal delay for Firefox initialization
    HEADLESS: bool = True  # Run Firefox in headless mode (no GUI, better performance)

    # ── Multi-lane scraping (Horizon 1) ──────────────────────────────────────
    # LoLalytics lane identifiers, as used in ?lane= URLs and stored in the
    # matchups/synergies `lane` column.
    LANES: tuple = ("top", "jungle", "middle", "bottom", "support")

    # Stored value for rows whose lane is unknown (discovery failure, legacy
    # scrape). SPEC-03 B8: NULL is never used in `lane` — SQLite treats
    # NULL != NULL, so a unique index on (champion, enemy, lane) would not
    # constrain untagged rows at all.
    DEFAULT_LANE: str = "default"

    # A lane is scraped for a champion when its share of the champion's games
    # exceeds this threshold. Originally 10.0 (ROADMAP_2026.md H1: « lanes à
    # pickrate >10% »); révisé à 5.0 par SPEC-09 E2 (2026-09-05) — mesuré sur
    # la base du 2026-09-05, 10% laissait invisibles 60 combos
    # (champion, lane) qui se jouent réellement (283 -> 343 combos, soit
    # +21%), typiquement les picks de niche où un coach a le plus de valeur
    # (ex: Malphite middle 8.7%, Pantheon middle 9.0%, Lissandra top 9.6%).
    # Coût accepté : scrape complet ~45 -> ~55 min (+21% de pages, 5 workers).
    LANE_PICKRATE_THRESHOLD: float = 5.0

    # Lane discovery is plain HTTP (the distribution is in the SSR HTML,
    # no JS rendering needed) — much cheaper than a Selenium page load.
    LANE_DISCOVERY_TIMEOUT: int = 20
    LANE_DISCOVERY_MAX_WORKERS: int = 8
    LANE_DISCOVERY_USER_AGENT: str = (
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:127.0) Gecko/20100101 Firefox/127.0"
    )

    # Firefox profile path for Cloudflare bypass via cf_clearance cookie reuse.
    # Set to an existing Firefox profile that has already solved CF challenges on
    # lolalytics.com.  The scraper copies only cookies.sqlite from this directory
    # so parallel workers don't conflict with Firefox's profile lock.
    #
    # How to set up:
    #   1. Open Firefox → about:profiles → Create a New Profile named "lolalytics"
    #   2. Launch that profile, browse to lolalytics.com, solve any CF challenge
    #   3. Navigate a few champion pages to accumulate cf_clearance cookies
    #   4. Close Firefox (important: releases the profile lock)
    #   5. Open Firefox → about:profiles, click "Open Folder" for the profile
    #   6. Paste that path here (raw string, forward slashes or escaped backslashes)
    #
    # Example (Windows):
    #   FIREFOX_PROFILE_PATH: str = r"C:\Users\Paul\AppData\Roaming\Mozilla\Firefox\Profiles\xxxxxxxx.lolalytics"
    FIREFOX_PROFILE_PATH: str = ""


@dataclass
class AnalysisConfig:
    """Configuration for champion analysis and tier list generation."""

    # Minimum thresholds for data quality
    # Valeurs scalées à ~40% des seuils Diamond+ d'origine (2000/10000/200) suite
    # au passage au tier Master+ (config.LOLALYTICS_TIER) : le volume de games
    # observé à Master+ tourne autour de 37-39% du volume Diamond+ pour un
    # champion donné (mesuré sur lolalytics, 2026-09).
    MIN_GAMES_THRESHOLD: int = 800  # Minimum total games for tier lists
    MIN_GAMES_COMPETITIVE: int = 4000  # Higher threshold for competitive
    MIN_PICKRATE: float = 0.5  # Minimum pickrate % for matchup inclusion
    MIN_MATCHUP_GAMES: int = 80  # Minimum games for matchup reliability

    # Sentinel `lane` value in champion_scores for the toutes-lanes aggregate
    # score (fallback for multi-lane/custom pools). Distinct from
    # ScrapingConfig.LANES (top/jungle/middle/bottom/support), which tag the
    # lane-scoped rows used for role-specific tier lists.
    ALL_LANES_KEY: str = "all"

    # Lissage de confiance : un matchup à CONFIDENCE_K parties reçoit la moitié
    # du poids d'un matchup infiniment observé. Les petits échantillons sont
    # ramenés vers le neutre plutôt que comptés au même titre que les gros.
    #
    # SPEC-13 : n'est plus la valeur utilisée par le Live Coach, seulement son
    # REPLI. Le K réel est mesuré sur les données à chaque scrape par
    # src/analysis/shrink.py et stocké dans db_meta, par type de table — il
    # dépend de la méta, une constante ne peut pas le suivre. Mesuré à ~1900
    # sur les matchups et ~4000-20000 sur les synergies : 500 sous-shrinkait
    # d'un facteur 4 à 40. (La justification d'origine — « la médiane de la base
    # est ~1 300 parties » — était fausse de surcroît : la médiane mesurée est
    # de 225 parties.)
    CONFIDENCE_K: int = 500

    # SPEC-13 : garde-fous sur le K estimé. Un scrape dégénéré (table tronquée,
    # winrates aberrants) produirait un var_signal absurde ; ces bornes
    # l'empêchent soit d'annuler le modèle (K énorme = tout shrinké à zéro),
    # soit de le rendre crédule (K proche de 0 = plus aucun lissage). Larges
    # exprès : elles attrapent l'accident, pas la dérive de méta.
    SHRINK_K_MIN: int = 100
    SHRINK_K_MAX: int = 50000

    # Borne haute de la bissection du MLE, en points de winrate². Le signal
    # mesuré vaut ~1.4 sur les matchups : 100 est deux ordres de grandeur
    # au-dessus, donc jamais atteint sur des données saines.
    SHRINK_MAX_SIGNAL_VARIANCE: float = 100.0

    # Blindabilité (matrice des postes, tirage). Part des parties d'un champion sur un poste pour
    # l'y ranger : 0,5 reproduit le mieux la matrice de MachineLoLing (0,96 de corrélation).
    BLINDABILITY_MAIN_SHARE: float = 0.5
    # Somme des `games` de ses lignes de matchups sur la lane, soit ~4,5 fois ses parties réelles.
    # 15 000 garde les tops de niche (Yorick 33 000, Aurora 15 000) ; 40 000 les écartait.
    BLINDABILITY_MIN_GAMES: int = 15000

    # SPEC-05 B7 : pente du logit autour de p=0.5 (d(logit)/dp = 4 à p=0.5,
    # donc 1 point de winrate ~= 0.04 en log-odds). Remplace le delta2 * 1.0
    # identité de l'ancien delta2_to_win_advantage.
    LOGIT_PER_WINRATE_POINT: float = 0.04

    # Poids des trois termes du logit de draft (src/analysis/game_eval.py), en points de victoire par
    # point de winrate. SPEC-43 §8, tâche 211 : ajustés ensemble par régression logistique sur 96 987
    # parties classées de crawl.db (patch 16.20, mesure du 2026-10-25), IC 90 % de Wald entre
    # crochets ; gain de Brier hors pli +0,0015 [+0,0013 ; +0,0018]. Confirmés sur 5 140 parties 16.21
    # par scripts/backtest_draft_model.py (chaque valeur dans l'IC de ce second ajustement).
    # Avant SPEC-43 : K_MATCHUP 1,0 et K_SYNERGY 0,5 (valeurs de départ jamais calibrées).
    K_MATCHUP: float = 0.68  # [0,61 ; 0,75]
    K_SYNERGY: float = 1.49  # [1,10 ; 1,87]
    # Force intrinsèque : winrate de lane rétréci moins la moyenne de la lane (SPEC-43).
    K_INTRINSIC: float = 0.83  # [0,77 ; 0,89]

    # Doit changer à chaque modification de LOGIT_PER_WINRATE_POINT/K_MATCHUP/
    # K_SYNERGY/K_INTRINSIC/CONFIDENCE_K, sinon scripts/calibrate_model.py mélange des
    # prédictions issues de modèles différents.
    #
    # SPEC-12 : le Live Coach prédit maintenant via src/analysis/game_eval.py
    # (somme sur les PAIRES, antisymétrique) et non plus via la somme des
    # score_against_team par champion. Modèle différent, donc version
    # différente — les 12 prédictions "b7-v1+lane-restante" déjà en base
    # restent lisibles à part, jamais mélangées à celles-ci.
    # SPEC-13 : le shrink des tables de paires n'est plus CONFIDENCE_K=500 mais
    # un K mesuré par type (cf. src/analysis/shrink.py). Les matchups pèsent ~2x
    # moins et les synergies ~10x moins qu'en spec12-v1 : même formule, poids
    # différents, donc prédictions non mélangeables avec les précédentes.
    # SPEC-43 : terme de force intrinsèque et trois K ajustés sur crawl.db.
    MODEL_VERSION: str = "spec43-v1"

    # SPEC-05 §4 B7 step 5 : en dessous de ce nombre de prédictions
    # labellisées, une courbe de calibration ou un k_m/k_s suggéré est du
    # bruit, pas un signal. Déplacé depuis scripts/calibrate_model.py
    # (SPEC-08) car src/draft/outcome_tracker.py doit afficher la même
    # valeur dans son compteur de progression ("n / 30 requises").
    MIN_ROWS_FOR_CALIBRATION: int = 30

    # SPEC-12 : au-delà de MIN_ROWS_FOR_CALIBRATION, le diagnostic de
    # calibration se re-déclenche automatiquement (console du Draft Coach)
    # tous les AUTO_CALIBRATION_CHECK_INTERVAL prédictions labellisées
    # supplémentaires -- plutôt qu'à chaque partie une fois le seuil franchi,
    # ce qui répéterait un rappel quasi identique après chaque game.
    AUTO_CALIBRATION_CHECK_INTERVAL: int = 20

    # Garde-fou de la proposition « Appliquer ? o/n » (src/draft/calibration_
    # notice.py) : pas avant ce nombre de parties, et seulement si l'intervalle
    # de confiance bootstrap du facteur d'échelle exclut 1,0 sans toucher 0
    # (à 53 parties, l'IC90 allait de -0,16 à 1,36 : du bruit).
    CALIBRATION_APPLY_MIN_ROWS: int = 100
    CALIBRATION_CI_CONFIDENCE: float = 0.90
    CALIBRATION_CI_RESAMPLES: int = 200

    # SPEC-11 (étage b, "1 ply glouton") : le terme de risque de
    # src/analysis/one_ply_lookahead.py moyenne les LOOKAHEAD_TOP_K pires
    # delta2 plausibles restants (parmi ceux qui passent filter_valid_
    # matchups) et l'ajoute -- jamais ne le substitue -- à la contribution
    # des slots ennemis encore inconnus. Petit par construction : plus il
    # est grand, plus le "pire cas" se rapproche d'une moyenne banale et
    # perd son sens.
    LOOKAHEAD_TOP_K: int = 3

    # Poids du terme de risque ci-dessus dans la moyenne pondérée globale
    # (mêmes unités que blind_picks/SAME_LANE_WEIGHT : un poids de 1.0 pèse
    # comme un ennemi connu de plus). Terme additif et strictement monotone
    # (min/moyenne d'un sous-ensemble <= moyenne de l'ensemble) : ne peut
    # jamais améliorer le score, seulement le dégrader ou le laisser
    # inchangé -- voir one_ply_lookahead.py pour pourquoi cette propriété
    # est ce qui distingue ce terme d'une resimulation naïve.
    LOOKAHEAD_WEIGHT: float = 1.0

    # Tier thresholds (0-100 scale)
    TIER_THRESHOLDS: Dict[str, float] = field(
        default_factory=lambda: {
            "S": 75.0,  # S-Tier: 75-100
            "A": 50.0,  # A-Tier: 50-75
            "B": 25.0,  # B-Tier: 25-50
            "C": 0.0,  # C-Tier: 0-25
        }
    )

    # Matchup quality thresholds
    DECENT_MATCHUP_THRESHOLD: float = 0.0  # delta2 > 0
    GOOD_MATCHUP_THRESHOLD: float = 1.0  # Good matchup
    EXCELLENT_MATCHUP_THRESHOLD: float = 2.5  # Excellent matchup

    # Normalization ranges
    MIN_DELTA2: float = -3.0
    MAX_DELTA2: float = 3.0
    MAX_VARIANCE: float = 10.0
    MAX_PEAK_IMPACT: float = 2.0

    # SPEC-41 §4.5 : étude du terme de maîtrise personnelle (scripts/measure_mastery_term.py).
    # Un joueur focal a assez de parties lues dans crawl.db pour une maîtrise sans la partie prédite
    # (5 239 joueurs en ont 20 ou plus, SPEC-33 §1) ; bootstrap à l'ordre de grandeur de SPEC-35 ;
    # 5 blocs de joueurs, comme les validations croisées de SPEC-20 à SPEC-35 ; SoloQ seule (§2).
    MASTERY_STUDY_MIN_GAMES: int = 10
    MASTERY_STUDY_BOOTSTRAP: int = 1_000
    MASTERY_STUDY_FOLDS: int = 5
    MASTERY_STUDY_SEED: int = 41
    MASTERY_QUEUE_IDS: Tuple[int, ...] = (420,)
    # SPEC-41 §8, tâche 199 (81 969 parties de crawl.db, variante a) : un point d'impact ΔP rétréci vaut
    # 0,0717 logit, avec le rétrécissement de la population K = 42,4. Les deux vont ensemble : le
    # coefficient recalibre ce rétrécissement précis, l'un sans l'autre fausse le terme.
    MASTERY_LOGIT_PER_POINT: float = 0.0717
    MASTERY_K: float = 42.4

    # SPEC-43 §4.2, tâche 210 : backtest du modèle de draft (scripts/backtest_draft_model.py).
    # Files 420 (SoloQ) et 440 (Flex), comme le backtest de SPEC-43 §1.3 (96 987 parties retenues).
    BACKTEST_QUEUE_IDS: Tuple[int, ...] = (420, 440)
    # SPEC-43 §4.2 : écarte les remakes et les abandons précoces (même seuil que SPEC-43 §1.3, 15 min).
    BACKTEST_MIN_DURATION_S: int = 900
    # SPEC-43 §1.3 : validation croisée à 5 plis, comme les validations de SPEC-20 à SPEC-41.
    BACKTEST_FOLDS: int = 5
    # SPEC-43 §1.3 : 200 tirages bootstrap pour les IC des gains d'AUC et de Brier.
    BACKTEST_BOOTSTRAP: int = 200
    # Graine du découpage en plis et du bootstrap, égale au numéro de la spec : mesure reproductible.
    BACKTEST_SEED: int = 43
    # SPEC-43 §2 : quantile normal bilatéral de l'IC 90 % de Wald des coefficients (1,645).
    BACKTEST_Z90: float = 1.645


@dataclass
class DraftConfig:
    """Configuration for real-time draft monitoring."""

    # Polling and interaction
    POLL_INTERVAL: float = 1.0  # Check draft state every N seconds
    # Sans lockfile, chercher le client LoL parcourt tous les processus (1 s de CPU, 2026-11-06) :
    # un parcours vide est gardé pour tout le processus pendant ce délai. Le lockfile reste lu à
    # chaque appel, donc une installation standard est vue dès le lancement de League.
    LCU_PROCESS_SCAN_ABSENT_TTL_S: float = 30.0
    # Sondages « hors champ select » de suite avant de vider l'écran de draft : un appel LCU qui
    # échoue (délai, 5xx) répond comme une sortie de draft, et rien ne redessine l'écran ensuite.
    CHAMP_SELECT_EXIT_TICKS: int = 3
    # SPEC-21 : bans conseillés que le snapshot de draft porte (la console en affiche 3).
    SNAPSHOT_BAN_COUNT: int = 4
    # SPEC-21 grimoire : menaces lues pour annoter tous les champions en phase de bans, et part
    # minimale (en %) d'une lane pour qu'un champion y figure.
    GRIMOIRE_BAN_ROWS: int = 250
    GRIMOIRE_ROLE_SHARE: float = 5.0
    AUTO_HOVER_DELAY: float = 0.5  # Delay before auto-hovering champion

    # Feature toggles
    AUTO_BAN_ENABLED: bool = True
    AUTO_ACCEPT_QUEUE_ENABLED: bool = False

    # SPEC-06 E7: below this total games (all matchups for a candidate
    # champion combined), the sample is too thin to score during live draft.
    # Scalé à ~40% (500->200) suite au passage au tier Master+, voir
    # AnalysisConfig.MIN_GAMES_THRESHOLD.
    MIN_CHAMPION_GAMES: int = 200

    # SPEC-14 : paliers (en points de winrate) des chevrons de la colonne DUEL
    # de l'analyse finale — 1 chevron à partir de 1.0, 2 à 2.0, 3 à 3.0. Les deux
    # premiers reprennent les paliers des anciens marqueurs [+]/[++].
    DUEL_ARROW_THRESHOLDS: tuple = (1.0, 2.0, 3.0)

    # SPEC-24 tâche 102 : gain minimal (points de victoire prédite) pour conseiller un échange. Départ :
    # l'ordre de grandeur d'un palier de DUEL ; à recalibrer sur le bruit du modèle (tâche 103).
    SWAP_MIN_GAIN_PTS: float = 1.0

    # SPEC-27 : vérification des postes adverses en partie. Le relevé de la Live Client API doit
    # rester identique pendant ce temps de jeu (s) avant d'être pris en compte : 10 s, sans échange
    # de lane observé sur le relevé du 2026-10-12 (SPEC-27 §4.1). Recalculs au plus par partie :
    # borne de sûreté contre un champ instable, aucune mesure derrière.
    REALITY_STABLE_S: float = 10.0
    REALITY_MAX_CORRECTIONS: int = 3

    # SPEC-15 / ADR-003 : build OneTricks importée au lock-in. Le User-Agent de
    # navigateur fait passer le checkpoint anti-bot Vercel, acceptable tant que
    # le volume reste celui d'une consultation manuelle (2 pages par draft).
    # La page répond en 0,1-2,3 s : le timeout borne le pire cas dans la boucle.
    LOADOUT_TIMEOUT_SECONDS: float = 5.0
    LOADOUT_USER_AGENT: str = (
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 "
        "(KHTML, like Gecko) Chrome/128.0 Safari/537.36"
    )
    # Risque du test binomial qui décide si le duel change un composant de la
    # build générale (SPEC-15 §3.2.1). Plus haut = plus de substitutions, et
    # plus de bruit : sur 40 parties de duel, 0.05 ne laisse passer que des
    # écarts francs (Fatigue contre Draven : 12 % contre < 4 %).
    LOADOUT_MATCHUP_ALPHA: float = 0.05
    # Import automatique de la build au lock-in (SPEC-15). False = aucun appel
    # à OneTricks ni écriture dans le client.
    AUTO_IMPORT_LOADOUT: bool = True
    # Préfixe de la page de runes et du set d'items écrits par le coach : seuls
    # les éléments portant ce préfixe sont jamais supprimés ou remplacés.
    LOADOUT_PREFIX: str = "LS "
    # Plafond du bloc « Situationnels » : les suites du core choisi (popPath
    # d'OneTricks), hors départ, core, bottes et composants déjà listés (SPEC-31).
    LOADOUT_SITUATIONAL_ITEMS: int = 8
    # Une suite du core n'est gardée que si elle est prise par au moins cette part
    # des parties du core ET par au moins ce nombre de parties : à 5 % et 3 parties,
    # Guardian Angel d'Ambessa (1,2 %, 1,7 partie) tombe, Bloodthirster de Jinx
    # (5,2 %, 9 parties) reste (mesure du 2026-10-12, SPEC-31 §1).
    LOADOUT_PATH_MIN_SHARE: float = 0.05
    LOADOUT_PATH_MIN_GAMES: int = 3
    # Sets d'objets écrits dans le client : les 3 builds les plus jouées (SPEC-60 §4.4,
    # demande de @pj35 du 2026-11-29, « le Top 3 »).
    LOADOUT_ITEM_SETS: int = 3
    # Parties de duel minimales pour qu'un onglet du duel entre dans le classement des sets
    # (SPEC-60 §4.4) : égal à LOADOUT_PATH_MIN_GAMES, validé le 2026-11-29.
    LOADOUT_BUILD_MIN_DUEL_GAMES: int = 3
    # Pages de runes proposées au choix dans la draft (SPEC-38) : la page de l'import, puis
    # les plus jouées ensuite ; 3 = la demande de @pj35 du 2026-10-20.
    LOADOUT_RUNE_PAGES: int = 3

    # Draft phase detection
    READY_CHECK_COOLDOWN: float = 2.0  # Seconds after accepting queue

    # Matchup vs synergy blend for the final recommendation score
    DEFAULT_SYNERGY_WEIGHT: float = 0.5  # 0.0 = matchup only, 1.0 = synergy only
    # Formula (DraftScorer.final_score):
    #   final_score = matchup_score * min(1, 2 * (1 - synergy_weight))
    #               + synergy_score * min(1, 2 * synergy_weight)
    # At the default 0.5, both coefficients clamp to 1, so this is exactly
    # matchup_score + synergy_score (unchanged historical behavior).
    #
    # N'est PLUS demandé à l'utilisateur : le curseur interactif ne pilotait
    # que DraftMonitor, dont le DraftScorer n'avait plus d'appelant depuis
    # SPEC-12 (le Live Coach passe par game_eval et DraftSearch, qui utilisent
    # analysis_config.K_SYNERGY). Reste un réglage développeur sur le seul
    # chemin qui mélange encore les deux scores : Assistant.draft_scorer, servi
    # au Team Builder et à RecommendationEngine. La valeur 0.5 y est la seule
    # jamais utilisée, ce qui y réduit final_score à une addition.

    # ── SPEC-48 : réponse du vis-à-vis (src/draft/search.py) ──

    # Candidats de la réponse du vis-à-vis non vu : les N champions les plus joués
    # de ma lane (SPEC-17 §4.1). 8 est la valeur mesurée en SPEC-48 §1.3 : même n° 1
    # que le minimax retiré sur 90 % des positions. Les 8 plus joués couvrent 27 %
    # des games en top, 37 % en jungle, 34 % en mid, 56 % en bot, 42 % en support.
    SEARCH_TOP_N: int = 8

    # ── SPEC-46 : stratégies de draft (src/analysis/strategy.py) ──

    # Stratégie active quand aucune n'est choisie, et repli d'une stratégie inconnue.
    # Arbre : arbitrage SPEC-54 §2 (classement par l'arbre du pool).
    STRATEGY_DEFAULT: str = "Arbre"

    # Poids maximal d'un terme. 0 coupe le terme, 1 garde la valeur calibrée.
    STRATEGY_WEIGHT_MAX: float = 3.0

    # Pas des curseurs de poids de l'écran Stratégies.
    STRATEGY_WEIGHT_STEP: float = 0.25

    # Nombre de stratégies, système comprises : les boutons de la rangée de draft doivent tenir.
    STRATEGY_MAX_COUNT: int = 6

    # Longueur maximale d'un nom de stratégie, pour la même raison.
    STRATEGY_NAME_MAX: int = 14

    # ── SPEC-08 : boucle de mesure (résultat de partie automatique via LCU) ──

    # Fenêtre max entre la fin d'une draft et le début de la partie
    # correspondante dans l'historique LCU. 6 h couvre une partie lancée après
    # une longue file ou une pause, sans risquer d'apparier la session du soir
    # avec celle du lendemain matin.
    OUTCOME_MATCH_WINDOW_HOURS: float = 6.0

    # Nombre de prédictions en attente examinées au démarrage (rattrapage).
    OUTCOME_BACKFILL_LIMIT: int = 20

    # Parties lues dans l'historique LCU à chaque tentative de résolution.
    # Attention : le paramètre `endIndex` de l'endpoint est INCLUSIF (vérifié
    # 2026-09-05), donc la requête utilise endIndex = OUTCOME_HISTORY_DEPTH - 1.
    OUTCOME_HISTORY_DEPTH: int = 10

    # Champions communs exigés (sur 5) entre une prédiction et une partie, des
    # deux côtés — alliés ET ennemis. 4 tolère un pick modifié après le log de
    # fin de draft.
    OUTCOME_MIN_ALLY_OVERLAP: int = 4

    # Phases gameflow déclenchant une tentative de résolution.
    OUTCOME_TRIGGER_PHASES: tuple = ("WaitingForStats", "PreEndOfGame", "EndOfGame")

    # Fenêtre d'après-partie (résultat SPEC-08, capture SPEC-19), hors
    # champion select : l'historique LCU a ~5 min de retard, et l'écran de fin
    # et la notification de LP disparaissent dès la draft suivante (mesuré le
    # 2026-09-28). Une tentative toutes les RETRY_INTERVAL secondes.
    POST_GAME_RETRY_INTERVAL: float = 5.0
    POST_GAME_RETRY_WINDOW: float = 600.0

    # SPEC-28 : chronomètre des tours du monitor (`TickTimer`). Un tour plus long que TICK_SLOW_S
    # (cadence moyenne observée : 1,3 à 2,3 s) est écrit au journal avec ses étapes d'au moins
    # TICK_STEP_MIN_S ; au-delà de TICK_ALERT_S (trois requêtes LCU au timeout) la console alerte.
    TICK_SLOW_S: float = 3.0
    TICK_ALERT_S: float = 15.0
    TICK_STEP_MIN_S: float = 0.5
    TICK_LOG_MAX_BYTES: int = 1_000_000
    TICK_LOG_BACKUPS: int = 3

    # SPEC-25 : suivi de la phase gameflow (`PhaseTracker`). L'événement WebSocket donne la phase à
    # l'instant du changement (relevé du 2026-10-07), le sondage de rattrapage couvre un événement
    # manqué, une reconnexion et le mode console. Pendant la fin de partie, l'écran de fin et la
    # notification de LP ne répondent que tant que la phase dure : une lecture par seconde.
    PHASE_POLL_S: float = 2.0
    PHASE_POST_POLL_S: float = 1.0
    # Sans confirmation de la phase (événement ou sondage réussi) depuis ce délai, le tracker la
    # déclare inconnue (None) et le monitor relit la phase lui-même.
    PHASE_STALE_S: float = 10.0
    # Client fermé : au plus une recherche des identifiants (scrutation des processus) par délai.
    PHASE_CREDENTIALS_RETRY_S: float = 10.0
    # Phases du LCU (`GameflowPhase`) rangées par famille ; la famille `post` est
    # `OUTCOME_TRIGGER_PHASES`, sa seule source. Une phase absente est `unknown`.
    PHASE_KINDS: Dict[str, str] = field(
        default_factory=lambda: {
            "None": "idle",
            "Lobby": "idle",
            "Matchmaking": "queue",
            "ReadyCheck": "queue",
            "ChampSelect": "draft",
            "GameStart": "game",
            "InProgress": "game",
            "Reconnect": "game",
            "FailedToLaunch": "error",
            "TerminatedInError": "error",
        }
    )


@dataclass
class RoleInferenceConfig:
    """Configuration for team role inference (SPEC-04 B4, src/role_inference.py)."""

    # Floor applied to a champion's lane share before taking log() — a lane
    # never played (share=0) must become an improbable assignment, not an
    # impossible one (log(0)), since the only valid assignment sometimes
    # requires it (exotic comp). In percent, same unit as champion_lanes.share.
    EPSILON: float = 0.5

    # Weighting of enemy matchups by lane proximity when scoring a candidate
    # (SPEC-04 §4.3): the enemy sharing our lane is the direct counter and
    # counts more than the rest of the enemy team. Provisional values, to be
    # calibrated with SPEC-05.
    SAME_LANE_WEIGHT: float = 2.0
    OTHER_LANE_WEIGHT: float = 1.0

    # Below this confidence, the Live Coach display flags an inferred role
    # with "?" so the player knows to double check it (SPEC-04 B5).
    ROLE_CONFIDENCE_WARN: float = 0.6


@dataclass
class UIConfig:
    """Configuration for user interface and display."""

    # Results display
    DEFAULT_RESULTS_COUNT: int = 10
    # SPEC-06 E7: arbitré à 3 pour matcher le comportement existant du draft
    # coach (top 3 affiché en direct), au lieu de la valeur 5 jamais câblée.
    MAX_RECOMMENDATIONS: int = 3

    # Table formatting
    TABLE_WIDTH: int = 80
    COLUMN_SEPARATOR: str = " | "

    # Console output
    VERBOSE_MODE: bool = False


@dataclass
class XPathConfig:
    """XPath selectors for web scraping (LoLalytics)."""

    # Matchup data paths
    WINRATE_XPATH: str = "/html/body/main/div[5]/div[1]/div[2]/div[3]/div/div/div[1]/div[1]/text()"
    GAMES_XPATH: str = "/html/body/main/div[5]/div[1]/div[2]/div[3]/div/div/div[2]/div[1]/text()"

    # Matchup row base path
    MATCHUP_ROW_BASE: str = "/html/body/main/div[6]/div[1]/div[{index}]/div[2]/div"

    # Synergies button (LoLalytics: Click to switch from Counters to Synergies)
    # Note: LoLalytics uses a <div> containing <span>Common Teammates</span> (as of 2026-01-17)
    # The span itself has pointer-events-none, so we click the parent div
    SYNERGIES_BUTTON_XPATH: str = "//span[text()='Common Teammates']/.."


@dataclass
class PoolStatisticsConfig:
    """Configuration for pool statistics analysis."""

    # Minimum thresholds for data quality in pool statistics
    # Scalé à ~40% (100->40) suite au passage au tier Master+, voir
    # AnalysisConfig.MIN_GAMES_THRESHOLD.
    MIN_GAMES_THRESHOLD: int = 40  # Minimum total games for sufficient data
    MIN_PICKRATE: float = 0.5  # Minimum pickrate % for matchup inclusion

    # SPEC-49 : suggestions de pool à swiper.
    # Sous 1 % des parties de la lane, des hors-rôle à petit échantillon dominent
    # (Zoe, Kassadin, mesure 2026-11-03).
    POOL_SWIPE_MIN_POPULARITY: float = 0.01
    # Bruit entre deux scrapes sur la valeur d'un trio : 0,2 à 0,4 pt (mesure 2026-11-01).
    POOL_SWIPE_NOISE_PT: float = 0.2
    # Glisser minimal (px) qui vaut « prendre » ou « passer » ; à régler à la recette.
    POOL_SWIPE_DRAG_PX: int = 80
    # Duels affichés par carte, dans chaque sens (gagnés, perdus).
    POOL_SWIPE_DUELS_SHOWN: int = 3
    # Tirages du blind : le pire duel sur 7 adversaires tirés selon la popularité
    # (mesure Blindabilité du 2026-11-01).
    POOL_BLIND_DRAWS: int = 7

    # SPEC-50 : générateur de pools (taille proposée par défaut et bornes, arbitrage du 2026-11-06).
    POOL_GEN_DEFAULT_SIZE: int = 5
    POOL_GEN_MIN_SIZE: int = 3
    POOL_GEN_MAX_SIZE: int = 6
    # Résultats du générateur gardés en mémoire par le client ; au-delà, le cache est vidé.
    POOL_GEN_CACHE_MAX: int = 32


@dataclass
class SynergyConfig:
    """Configuration for champion synergy analysis and scoring."""

    # Minimum thresholds for synergy data quality
    MIN_SYNERGY_PICKRATE: float = 0.5  # Minimum pickrate % for synergy inclusion
    MIN_SYNERGY_GAMES: int = 200  # Minimum games for synergy reliability

    # Synergy scoring weight: SPEC-05 B7 replaced SYNERGY_BONUS_MULTIPLIER with
    # analysis_config.K_SYNERGY (same role, interpretable scale — see
    # ChampionScorer.calculate_final_score_with_synergies). Don't reintroduce
    # a second multiplier here; the two must never coexist (SPEC-05 §7).

    # Synergy aggregation method
    USE_WEIGHTED_AVERAGE: bool = True  # Weight synergies by ally pickrate
    # If True: synergy_bonus = sum(delta2 * pickrate) / sum(pickrate)
    # If False: synergy_bonus = average(delta2) for all allies

    # Feature toggle
    SYNERGIES_ENABLED: bool = True  # Global toggle for synergy feature
    # If False, synergy bonus = 0 (backward compatible behavior)

    # Display configuration
    SHOW_SYNERGY_DETAILS: bool = True  # Show detailed synergy breakdown in UI
    MAX_SYNERGIES_DISPLAYED: int = 5  # Maximum number of top synergies to display


@dataclass
class DataQualityConfig:
    """Volumetric completeness thresholds for the scraping pipeline (Horizon 1).

    Goal: a silent data loss like 2026-06-01 (40k -> 16k matchups, nobody
    noticed for 10 days) must make the pipeline fail LOUDLY instead.

    Calibration notes (2026-06-12):
    - A single LoLalytics lane page yields ~94 matchups above the 0.5%
      pickrate cutoff, so a champion playing 1 lane lands around ~90.
      FAUX (2026-09-24) : ces ~90 étaient 5 rangées × ~18 cellules, le
      carrousel virtualisé n'étant jamais défilé (bug corrigé dans
      parser.py). Une page lue en entier donne ~170 adversaires distincts
      (Sion top : 172). Les deux seuils ci-dessous restent des planchers
      valides ; à relever après le premier scrape complet corrigé.
    - Mono-lane DB (the failure mode): 16 179 matchups / 12 943 synergies.
    - Multi-lane at the original >10% lane threshold measured ~25k matchups
      (283 (champion, lane) combos, base 2026-09-05).
      MIN_TOTAL_MATCHUPS sits between the two.

    SPEC-09 E2 (2026-09-05): ScrapingConfig.LANE_PICKRATE_THRESHOLD lowered
    10% -> 5%, raising the combo count to ~343 (+21%) and the expected total
    matchups to ~30k. MIN_TOTAL_MATCHUPS is left at 20000 — still a valid
    floor under the higher volume, comfortably clear of the mono-lane
    failure mode — but recalibrate upward once real nightly runs at the new
    threshold confirm the actual total (see docs/runbook_scraping.md).
    """

    # Every champion in the champions table must have at least this many
    # matchup rows, all lanes combined. Catches per-champion scrape failures.
    MIN_MATCHUPS_PER_CHAMPION: int = 75
    MIN_SYNERGIES_PER_CHAMPION: int = 50

    # Global volumetry. Catches the mono-lane regression (16k rows) without
    # tripping on legitimate multi-lane runs (~25k+ rows).
    MIN_TOTAL_MATCHUPS: int = 20000
    MIN_TOTAL_SYNERGIES: int = 15000

    # SPEC-01 A4: share of champions allowed to be empty/below-threshold
    # before the run is BLOCKED rather than merely flagged as a warning.
    # Calibrated against the 2026-07-16 incident: 13/566 champions without
    # synergies (~2.3%) should have been a warning, not a full pipeline abort.
    MAX_INCOMPLETE_CHAMPIONS_RATIO: float = 0.05

    # Data freshness: warn at app startup when the last successful update
    # is older than this (the guard-rail that was missing when auto-update
    # silently died on 2026-03-19).
    FRESHNESS_WARNING_DAYS: int = 7

    # SPEC-01 A5: number of pre-scrape db.backup-*.db snapshots kept in
    # data/ after a successful ("ok" or "partial") run. Older ones are
    # purged so backups don't accumulate indefinitely.
    BACKUP_RETENTION: int = 3

    # SPEC-37 §2 : un seul run de mise à jour à la fois, console ou client.
    # Fichier relatif à la racine du projet ; contient le PID du run en cours.
    UPDATE_LOCK_FILE: str = "data/update.lock"


@dataclass
class DemoConfig:
    """Mode démo, captures et vitrine (SPEC-34). Valeurs de mise en scène, choisies sans mesure."""

    SCENE_DELAY_S: float = 2.5  # pause entre deux étapes du scénario en lecture continue
    INGAME_FRAME_STEP_S: float = 30.0  # temps de jeu simulé entre deux trames de la Live Client API
    # temps réel entre deux trames (une partie de 30 min en ~30 s)
    INGAME_FRAME_PERIOD_S: float = 0.5
    READY_TIMEOUT_S: float = 60.0  # `--scene` : attente de la première draft du Live Coach
    READY_POLL_S: float = 0.2
    # taille intérieure des captures (rendu de la vidéo)
    CAPTURE_SIZE: Tuple[int, int] = (1920, 1080)
    CAPTURE_RENDER_TIMEOUT_S: float = 15.0
    CAPTURE_SETTLE_S: float = 1.0  # fin des animations CSS avant la capture
    CAPTURE_INTRO_SETTLE_S: float = 3.0  # intro animée (« Partie trouvée » : impact à 1,4 s)
    CAPTURE_LONG_SETTLE_S: float = 6.0  # draft et revue : titres en runes, portraits, courbe tracée
    README_IMAGE_WIDTH: int = 1280
    README_IMAGE_MAX_KB: int = 400
    HERO_GIF_MAX_KB: int = 5000


@dataclass
class GamePlanConfig:
    """Indices mesurés par poste sur crawl.db (SPEC-58 §4.4, src/analysis/lane_indices.py)."""

    # Rétrécissement de la mesure du 2026-11-15 (SPEC-58 §1) : effet = somme / (n + K).
    LANE_INDEX_SHRINK_K: int = 30
    # Validé (@pj35, 2026-11-15) : gain de MSE hors échantillon minimal pour afficher un indice.
    LANE_INDEX_MIN_GAIN: float = 0.01
    # Image 6 requise pour compter les kills avant 6:00 (7 images, de 0 à 6).
    LANE_INDEX_MIN_FRAMES: int = 7
    # Libellés affichés pour chaque indice.
    LANE_INDEX_LABELS: Dict[str, str] = field(
        default_factory=lambda: {
            "cs_5": "CS à 5 min",
            "kills_6": "Kills en lane avant 6 min",
            "xp_3": "XP à 3 min",
        }
    )

    # Duel OneTricks (SPEC-59 §4.3) : validé (@pj35, 2026-11-25), minutes des écarts affichés.
    DUEL_GAP_MINUTES: Tuple[int, ...] = (5, 10, 15)
    # Solo kills et morts avant 6:00, même borne que l'indice kills_6 de SPEC-58.
    DUEL_SOLO_KILL_MINUTES: int = 6
    # Intervalle à 95 % des écarts moyens.
    DUEL_Z: float = 1.96
    # Tranches de durée de wF/lF, vues sur la page le 2026-11-25 (≤15 à 35+). Moins de libellés que
    # de tranches : les tranches en trop s'additionnent à la dernière (« 30+ »).
    DUEL_DURATION_LABELS: Tuple[str, ...] = ("< 15", "15-20", "20-25", "25-30", "30-35", "35+")
    DUEL_GAP_LABELS: Dict[str, str] = field(
        default_factory=lambda: {"gold": "Or", "cs": "CS", "xp": "XP"}
    )


# Global configuration instances
scraping_config = ScrapingConfig()
analysis_config = AnalysisConfig()
draft_config = DraftConfig()
role_inference_config = RoleInferenceConfig()
ui_config = UIConfig()
xpath_config = XPathConfig()
pool_stats_config = PoolStatisticsConfig()
synergy_config = SynergyConfig()
data_quality_config = DataQualityConfig()
demo_config = DemoConfig()
game_plan_config = GamePlanConfig()

# Calibration appliquée par l'utilisateur (« Appliquer ? o/n » du Live Coach) :
# K_MATCHUP, K_SYNERGY et MODEL_VERSION viennent de calibration.json s'il existe.
from .calibration_overrides import apply_overrides  # noqa: E402

apply_overrides(analysis_config)
