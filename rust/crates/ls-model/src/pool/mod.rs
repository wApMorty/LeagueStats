//! Pools de champions (SPEC-49, SPEC-50, SPEC-54) : arbre du pool et suggestions d'échanges.
//!
//! La tâche 333 porte l'arbre ([`tree`]) et `expected_min` ([`swipe`]), lus par la règle D
//! (`exposure`) ; le reste du module arrive avec la tâche 334.

pub mod swipe;
pub mod tree;
