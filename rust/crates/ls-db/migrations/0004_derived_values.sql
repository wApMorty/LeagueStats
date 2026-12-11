-- Valeurs dérivées recalculées après chaque scrape (SPEC-64 §4.3) : shrink K, ordre de pick, indices
-- par poste. Remplace les clés correspondantes de `db_meta` du Python ; une ligne par clé, JSON.

CREATE TABLE derived_values (
    key         TEXT PRIMARY KEY CHECK (key IN ('shrink_k', 'pick_order', 'lane_indices')),
    value       TEXT NOT NULL CHECK (json_valid(value)),
    computed_ms INTEGER NOT NULL
) STRICT;
