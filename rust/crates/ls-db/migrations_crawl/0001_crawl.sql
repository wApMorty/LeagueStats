-- Base du crawl (SPEC-64 §4.3, D4) : parties tierces lues, joueurs à visiter, historiques classés.
-- Cache recalculable, hors de la base de l'application, aucune donnée personnelle (`puuid` en clé).
-- Remplace `crawl_games`, `crawl_frontier` et `crawl_histories` du Python (`winprob/crawl.py`).

-- `raw_zst` : NULL = à lire ; vide = indisponible ; sinon zstd du JSON `{"game", "timeline"}`.
-- `created_ms` est tronqué à la seconde à l'écriture (le Python stockait des secondes).
CREATE TABLE crawl_games (
    game_id      INTEGER PRIMARY KEY,
    queue_id     INTEGER,
    game_version TEXT,
    created_ms   INTEGER NOT NULL,
    duration_s   INTEGER,
    blue_win     INTEGER CHECK (blue_win IN (0, 1)),
    depth        INTEGER NOT NULL,
    read_ms      INTEGER,
    raw_zst      BLOB
) STRICT;

-- Joueurs à visiter. `depth` 0 : le joueur lui-même, jamais visité ; `priority` : création (ms) de
-- la partie la plus récente vue.
CREATE TABLE crawl_players (
    puuid         TEXT PRIMARY KEY,
    depth         INTEGER NOT NULL,
    priority      INTEGER NOT NULL,
    discovered_ms INTEGER NOT NULL,
    visited_ms    INTEGER
) STRICT;

CREATE TABLE crawl_histories (
    puuid       TEXT NOT NULL,
    game_id     INTEGER NOT NULL,
    creation_ms INTEGER NOT NULL,
    queue_id    INTEGER,
    champion_id INTEGER,
    win         INTEGER,
    kills       INTEGER,
    deaths      INTEGER,
    assists     INTEGER,
    cs          INTEGER,
    duration_s  INTEGER,
    PRIMARY KEY (puuid, game_id)
) STRICT;

-- Index partiels de `crawl.py:INDEXES` : sans eux, chaque requête balaie les blobs.
CREATE INDEX crawl_games_todo ON crawl_games (depth, created_ms DESC) WHERE raw_zst IS NULL;
CREATE INDEX crawl_games_created ON crawl_games (created_ms);
CREATE INDEX crawl_games_version ON crawl_games (game_version);
CREATE INDEX crawl_games_read ON crawl_games (read_ms);
CREATE INDEX crawl_games_stored ON crawl_games (created_ms) WHERE raw_zst IS NOT NULL;
CREATE INDEX crawl_players_todo ON crawl_players (depth, priority DESC) WHERE visited_ms IS NULL;
