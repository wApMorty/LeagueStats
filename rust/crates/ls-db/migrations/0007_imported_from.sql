-- Origine de l'import définitif (SPEC-69 §4.1, tâche 375) : « date commit » du Python importé,
-- écrite par `import-legacy --final` ; NULL pour une base qui n'en vient pas.

ALTER TABLE settings ADD COLUMN imported_from TEXT;
