-- Suivi des scrapes Lolalytics (SPEC-63 §4.6) : une ligne par run de `ls-scrape`, quel qu'en soit
-- l'issue. Remplace `parsing_sessions` et `parsing_progress` du Python (sans lecteur).

CREATE TABLE scrape_runs (
    id           INTEGER PRIMARY KEY,
    started_ms   INTEGER NOT NULL,
    finished_ms  INTEGER NOT NULL,
    status       TEXT NOT NULL CHECK (status IN ('ok', 'partial', 'failed')),
    "window"     TEXT NOT NULL,
    tier         TEXT NOT NULL,
    pages_ok     INTEGER NOT NULL,
    pages_failed INTEGER NOT NULL,
    matchups     INTEGER NOT NULL,
    synergies    INTEGER NOT NULL,
    lanes        TEXT NOT NULL CHECK (json_valid(lanes)),
    warnings     TEXT NOT NULL CHECK (json_valid(warnings)),
    error        TEXT
) STRICT;
