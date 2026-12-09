//! Rapport d'import (SPEC-62 §4.5) : lignes lues et écrites par table, avertissements, tailles des
//! bruts avant et après compression, durée.

use std::fmt;
use std::time::Duration;

/// Lignes d'une table : lues dans la source, écrites dans la destination.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableReport {
    /// Nom de la table de destination.
    pub name: &'static str,
    /// Lignes lues dans la source (ou d'où la table est dérivée).
    pub read: usize,
    /// Lignes écrites dans la destination.
    pub written: usize,
}

/// Rapport d'un import.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportReport {
    /// Tables importées, dans l'ordre d'écriture.
    pub tables: Vec<TableReport>,
    /// Avertissements (valeurs ignorées, expliquées).
    pub warnings: Vec<String>,
    /// Informations (fichier absent, source non fournie).
    pub infos: Vec<String>,
    /// Clés de préférences reprises de `user_prefs.json`.
    pub preferences: Vec<String>,
    /// Taille des bruts de parties avant compression, en octets.
    pub raw_bytes_before: u64,
    /// Taille des bruts de parties après compression zstd, en octets.
    pub raw_bytes_after: u64,
    /// Durée de l'import.
    pub duration: Duration,
}

impl ImportReport {
    /// Ajoute le rapport d'une table.
    pub(crate) fn table(&mut self, name: &'static str, read: usize, written: usize) {
        self.tables.push(TableReport {
            name,
            read,
            written,
        });
    }
}

impl fmt::Display for ImportReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for table in &self.tables {
            writeln!(
                f,
                "[DATA] {} : {} lues, {} écrites",
                table.name, table.read, table.written
            )?;
        }
        for warning in &self.warnings {
            writeln!(f, "[ALERTE] {warning}")?;
        }
        for info in &self.infos {
            writeln!(f, "[INFO] {info}")?;
        }
        if !self.preferences.is_empty() {
            writeln!(
                f,
                "[INFO] préférences reprises ({}) : {}",
                self.preferences.len(),
                self.preferences.join(", ")
            )?;
        }
        writeln!(
            f,
            "[DATA] bruts de parties : {} o avant compression, {} o après",
            self.raw_bytes_before, self.raw_bytes_after
        )?;
        write!(f, "[INFO] durée : {} ms", self.duration.as_millis())
    }
}
