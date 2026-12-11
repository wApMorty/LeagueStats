-- Cache des bans par pool (SPEC-65 §4.3), recalculé après chaque scrape : remplace
-- `pool_ban_recommendations` du Python. Une ligne par menace, `rank` 1 = la pire. Les trois colonnes
-- de réponse (écart à §4.3, décision 344 du plan) portent ce que lit le conseil de ban : la meilleure
-- réponse du pool, sa valeur et le nombre de matchups mesurés. Pas de clé étrangère vers `champions` :
-- le scrape réécrit le référentiel.

CREATE TABLE pool_bans (
    pool_id                 INTEGER NOT NULL REFERENCES pools(id) ON DELETE CASCADE,
    rank                    INTEGER NOT NULL CHECK (rank >= 1),
    champion_id             INTEGER NOT NULL,
    score                   REAL NOT NULL,
    best_response_champion  INTEGER NOT NULL,
    best_response_value     REAL NOT NULL,
    matchups_count          INTEGER NOT NULL,
    computed_ms             INTEGER NOT NULL,
    PRIMARY KEY (pool_id, rank)
) STRICT, WITHOUT ROWID;
