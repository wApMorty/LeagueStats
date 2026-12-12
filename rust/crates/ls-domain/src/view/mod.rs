//! Types d'échange entre l'application (`ls-app`) et ses écrans (`ls-ui`) : des vues prêtes à afficher,
//! textes déjà formatés. Les champs portent les noms des dictionnaires du client Python, pour que son
//! JSON serve de sortie attendue aux sondes de parité et de données au mode `demo`.

mod home;
mod status;

pub use home::{
    AxesView, FreeCard, GoalCard, GoalOption, GoalSlot, HomeView, LastGame, LastGames, Proposal,
    RankCard, ResultRow, ResultTable,
};
pub use status::{ClientStatus, Refusal};
