-- Données personnelles : comptes, parties, prédictions, rangs, coaching, plans (SPEC-62 §4.3).
-- Aucune clé étrangère vers `champions` : le scrape réécrit le référentiel. Bruts de `games` en zstd.

CREATE TABLE accounts (
    id    INTEGER PRIMARY KEY,
    puuid TEXT NOT NULL UNIQUE
) STRICT;

CREATE TABLE games (
    id              INTEGER PRIMARY KEY,
    account_id      INTEGER NOT NULL REFERENCES accounts(id),
    queue_id        INTEGER NOT NULL,
    created_ms      INTEGER NOT NULL,
    duration_s      INTEGER,
    participant_id  INTEGER,
    captured_ms     INTEGER NOT NULL,
    raw_game        BLOB NOT NULL,
    raw_timeline    BLOB,
    raw_eog         BLOB
) STRICT;

CREATE TABLE predictions (
    id                       INTEGER PRIMARY KEY,
    account_id               INTEGER REFERENCES accounts(id),
    created_ms               INTEGER NOT NULL,
    game_id                  INTEGER,
    strategy                 TEXT,
    model_version            TEXT NOT NULL,
    probability              REAL NOT NULL,
    outcome                  INTEGER CHECK (outcome IN (0, 1)),
    recommended_champion_id  INTEGER,
    picked_champion_id       INTEGER,
    adherence_gap_pts        REAL
) STRICT;

CREATE UNIQUE INDEX predictions_game_id ON predictions (game_id) WHERE game_id IS NOT NULL;

CREATE TABLE prediction_picks (
    prediction_id INTEGER NOT NULL REFERENCES predictions(id) ON DELETE CASCADE,
    side          TEXT NOT NULL CHECK (side IN ('ally', 'enemy')),
    slot          INTEGER NOT NULL CHECK (slot BETWEEN 0 AND 4),
    champion_id   INTEGER NOT NULL,
    role          TEXT CHECK (role IN ('top', 'jungle', 'middle', 'bottom', 'support')),
    PRIMARY KEY (prediction_id, side, slot)
) STRICT, WITHOUT ROWID;

CREATE TABLE rank_snapshots (
    id          INTEGER PRIMARY KEY,
    account_id  INTEGER NOT NULL REFERENCES accounts(id),
    captured_ms INTEGER NOT NULL,
    queue       TEXT NOT NULL CHECK (queue IN ('RANKED_SOLO_5x5', 'RANKED_FLEX_SR')),
    tier        TEXT NOT NULL,
    division    TEXT,
    lp          INTEGER NOT NULL,
    wins        INTEGER,
    losses      INTEGER,
    lp_delta    INTEGER,
    game_id     INTEGER
) STRICT;

CREATE UNIQUE INDEX rank_snapshots_game_id ON rank_snapshots (game_id) WHERE game_id IS NOT NULL;

CREATE TABLE coaching_goals (
    id           INTEGER PRIMARY KEY,
    metric       TEXT NOT NULL,
    role         TEXT NOT NULL CHECK (role IN ('top', 'jungle', 'middle', 'bottom', 'support')),
    target       REAL NOT NULL,
    origin       TEXT NOT NULL CHECK (origin IN ('player', 'proposed')),
    status       TEXT NOT NULL CHECK (status IN ('active', 'acquired', 'dropped')),
    reference    TEXT NOT NULL DEFAULT 'norm' CHECK (reference IN ('norm', 'objective', 'fixed')),
    started_ms   INTEGER NOT NULL,
    acquired_ms  INTEGER
) STRICT;

CREATE TABLE goal_verdicts (
    goal_id  INTEGER NOT NULL REFERENCES coaching_goals(id),
    game_id  INTEGER NOT NULL REFERENCES games(id),
    value    REAL NOT NULL,
    held     INTEGER NOT NULL CHECK (held IN (0, 1)),
    PRIMARY KEY (goal_id, game_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE game_findings (
    game_id    INTEGER NOT NULL REFERENCES games(id),
    metric     TEXT NOT NULL,
    polarity   TEXT NOT NULL CHECK (polarity IN ('positive', 'negative')),
    z          REAL NOT NULL,
    reference  TEXT NOT NULL,
    rank       INTEGER NOT NULL,
    PRIMARY KEY (game_id, metric)
) STRICT, WITHOUT ROWID;

CREATE TABLE game_metrics (
    game_id           INTEGER NOT NULL REFERENCES games(id),
    participant_id    INTEGER NOT NULL,
    metric            TEXT NOT NULL,
    is_player         INTEGER NOT NULL DEFAULT 0 CHECK (is_player IN (0, 1)),
    role              TEXT CHECK (role IN ('top', 'jungle', 'middle', 'bottom', 'support')),
    champion_id       INTEGER,
    value             REAL NOT NULL,
    norm_mean         REAL,
    norm_sd           REAL,
    norm_n            INTEGER,
    z_norm            REAL,
    objective_value   REAL,
    objective_sd      REAL,
    objective_source  TEXT,
    z_objective       REAL,
    grid_version      INTEGER,
    PRIMARY KEY (game_id, participant_id, metric)
) STRICT, WITHOUT ROWID;

-- Pas de clé primaire : la table Python contient 97 doublons réels.
CREATE TABLE game_impacts (
    game_id       INTEGER NOT NULL REFERENCES games(id),
    participant_id INTEGER NOT NULL,
    event_ms      INTEGER NOT NULL,
    event_type    TEXT NOT NULL,
    delta_p       REAL NOT NULL,
    model_version TEXT NOT NULL
) STRICT;

CREATE INDEX game_impacts_game ON game_impacts (game_id);

CREATE TABLE game_plans (
    id           INTEGER PRIMARY KEY,
    champion_id  INTEGER NOT NULL,
    role         TEXT NOT NULL CHECK (role IN ('top', 'jungle', 'middle', 'bottom', 'support')),
    opponent_id  INTEGER NOT NULL DEFAULT 0,
    identity     TEXT,
    power_spikes TEXT,
    prio_1       TEXT CHECK (prio_1 IN ('moi', 'lui', 'egal')),
    prio_2       TEXT CHECK (prio_2 IN ('moi', 'lui', 'egal')),
    prio_3       TEXT CHECK (prio_3 IN ('moi', 'lui', 'egal')),
    prio_note    TEXT,
    wave_plan    TEXT CHECK (wave_plan IN ('crash_2', 'crash_3', 'crash_5', 'slow_push', 'freeze', 'let_push')),
    wave_note    TEXT,
    threats      TEXT,
    mid_game     TEXT,
    source       TEXT,
    updated_ms   INTEGER NOT NULL,
    UNIQUE (champion_id, role, opponent_id)
) STRICT;

-- Réglages : pools de champions, préférences, stratégies, exclusions, swipes, artefacts du modèle
-- (SPEC-62 §4.3). Aucune clé étrangère vers `champions`.

CREATE TABLE pools (
    id          INTEGER PRIMARY KEY,
    name        TEXT NOT NULL UNIQUE,
    role        TEXT CHECK (role IN ('top', 'jungle', 'middle', 'bottom', 'support')),
    description TEXT
) STRICT;

CREATE TABLE pool_champions (
    pool_id     INTEGER NOT NULL REFERENCES pools(id) ON DELETE CASCADE,
    position    INTEGER NOT NULL,
    champion_id INTEGER NOT NULL,
    PRIMARY KEY (pool_id, position),
    UNIQUE (pool_id, champion_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE settings (
    id                 INTEGER PRIMARY KEY CHECK (id = 1),
    auto_hover         INTEGER CHECK (auto_hover IN (0, 1)),
    auto_accept_queue  INTEGER CHECK (auto_accept_queue IN (0, 1)),
    auto_ban_hover     INTEGER CHECK (auto_ban_hover IN (0, 1)),
    active_pool_id     INTEGER REFERENCES pools(id) ON DELETE SET NULL,
    motion             TEXT,
    active_strategy    TEXT,
    meta_role          TEXT CHECK (meta_role IN ('top', 'jungle', 'middle', 'bottom', 'support')),
    scrape_tier        TEXT
) STRICT;

CREATE TABLE role_pools (
    role     TEXT PRIMARY KEY CHECK (role IN ('top', 'jungle', 'middle', 'bottom', 'support')),
    pool_id  INTEGER NOT NULL REFERENCES pools(id) ON DELETE CASCADE
) STRICT, WITHOUT ROWID;

CREATE TABLE strategies (
    name     TEXT PRIMARY KEY,
    force    REAL NOT NULL,
    duel     REAL NOT NULL,
    other    REAL NOT NULL,
    synergy  REAL NOT NULL,
    mastery  REAL NOT NULL,
    search   INTEGER NOT NULL CHECK (search IN (0, 1))
) STRICT, WITHOUT ROWID;

CREATE TABLE pool_exclusions (
    role         TEXT NOT NULL CHECK (role IN ('top', 'jungle', 'middle', 'bottom', 'support')),
    champion_id  INTEGER NOT NULL,
    PRIMARY KEY (role, champion_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE pool_swipes (
    role             TEXT NOT NULL CHECK (role IN ('top', 'jungle', 'middle', 'bottom', 'support')),
    champion_id      INTEGER NOT NULL,
    data_version_ms  INTEGER NOT NULL,
    PRIMARY KEY (role, champion_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE model_artifacts (
    name        TEXT NOT NULL CHECK (name IN ('winprob', 'calibration')),
    version     TEXT NOT NULL,
    content     TEXT NOT NULL CHECK (json_valid(content)),
    created_ms  INTEGER NOT NULL,
    PRIMARY KEY (name, version)
) STRICT, WITHOUT ROWID;
