-- Référentiel : champions, postes, matchups, synergies, scores (SPEC-62 §4.3).
-- Données réécrites à chaque scrape ; aucune table personnelle ne référence ces tables.

CREATE TABLE champions (
    id    INTEGER PRIMARY KEY,
    slug  TEXT NOT NULL UNIQUE,
    name  TEXT NOT NULL,
    title TEXT
) STRICT;

CREATE TABLE champion_roles (
    champion_id INTEGER NOT NULL REFERENCES champions(id) ON DELETE CASCADE,
    role        TEXT NOT NULL CHECK (role IN ('top', 'jungle', 'middle', 'bottom', 'support')),
    share       REAL NOT NULL,
    PRIMARY KEY (champion_id, role)
) STRICT;

CREATE TABLE matchups (
    champion_id INTEGER NOT NULL REFERENCES champions(id) ON DELETE CASCADE,
    enemy_id    INTEGER NOT NULL REFERENCES champions(id) ON DELETE CASCADE,
    role        TEXT NOT NULL CHECK (role IN ('top', 'jungle', 'middle', 'bottom', 'support')),
    winrate     REAL NOT NULL,
    delta1      REAL NOT NULL,
    delta2      REAL NOT NULL,
    pickrate    REAL NOT NULL,
    games       INTEGER NOT NULL,
    PRIMARY KEY (champion_id, enemy_id, role)
) STRICT, WITHOUT ROWID;

CREATE INDEX matchups_enemy_role ON matchups (enemy_id, role);

CREATE TABLE synergies (
    champion_id INTEGER NOT NULL REFERENCES champions(id) ON DELETE CASCADE,
    ally_id     INTEGER NOT NULL REFERENCES champions(id) ON DELETE CASCADE,
    role        TEXT NOT NULL CHECK (role IN ('top', 'jungle', 'middle', 'bottom', 'support')),
    winrate     REAL NOT NULL,
    delta1      REAL NOT NULL,
    delta2      REAL NOT NULL,
    pickrate    REAL NOT NULL,
    games       INTEGER NOT NULL,
    PRIMARY KEY (champion_id, ally_id, role)
) STRICT, WITHOUT ROWID;

CREATE INDEX synergies_ally_role ON synergies (ally_id, role);

CREATE TABLE champion_scores (
    champion_id  INTEGER NOT NULL REFERENCES champions(id) ON DELETE CASCADE,
    scope        TEXT NOT NULL CHECK (scope IN ('all', 'top', 'jungle', 'middle', 'bottom', 'support')),
    avg_delta2   REAL,
    variance     REAL,
    coverage     REAL,
    peak_impact  REAL,
    volatility   REAL,
    target_ratio REAL,
    PRIMARY KEY (champion_id, scope)
) STRICT;
