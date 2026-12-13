-- Référentiels remplacés par un scrape (SPEC-68 §4, tâche 368) : le mode « moyenne » du générateur
-- de pool les lit avec le référentiel courant. Remplace les sauvegardes `db.backup-*.db` du Python.
-- `content` : JSON compressé en zstd (postes, matchups, synergies). `scraped_ms` : fin du scrape
-- archivé, 0 pour des données importées ; sans unicité, l'ordre est celui de `id`.

CREATE TABLE scrape_archives (
    id         INTEGER PRIMARY KEY,
    scraped_ms INTEGER NOT NULL,
    content    BLOB NOT NULL
) STRICT;
