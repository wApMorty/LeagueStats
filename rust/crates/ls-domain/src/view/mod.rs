//! Types d'échange entre l'application (`ls-app`) et ses écrans (`ls-ui`) : des vues prêtes à afficher,
//! textes déjà formatés. Les champs portent les noms des dictionnaires du client Python, pour que son
//! JSON serve de sortie attendue aux sondes de parité et de données au mode `demo`.

mod draft;
mod grimoire;
mod home;
mod loadout;
mod plan;
mod status;

pub use draft::{
    Balance, BanCard, BanSlot, Empty, Me, Member, PickAdvice, RecCard, Seals, SkinCard, SkinRow,
    Skipped, Stage, StageState, StageView, StrategyChoice, Strips, SwapButton, SwapRequest,
};
pub use grimoire::{Chip, Grimoire, GrimoireView, Tile};
pub use home::{
    AxesView, FreeCard, GoalCard, GoalOption, GoalSlot, HomeView, LastGame, LastGames, Proposal,
    RankCard, ResultRow, ResultTable,
};
pub use loadout::{
    ItemBlock, LoadoutPages, LoadoutPlan, PageChoice, PagesReady, PlanReady, Rune, RunePage,
    RuneStyle, RunesPayload, SendOutcome, ShardRow, SpellOption, Unavailable,
};
pub use plan::{DuelView, GapCell, GapRow, IndexLine, PlanView, Rubric};
pub use status::{ClientStatus, Refusal};
