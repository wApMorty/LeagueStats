//! Types d'échange entre l'application (`ls-app`) et ses écrans (`ls-ui`) : des vues prêtes à afficher,
//! textes déjà formatés. Les champs portent les noms des dictionnaires du client Python, pour que son
//! JSON serve de sortie attendue aux sondes de parité et de données au mode `demo`.

mod client;
mod data;
mod draft;
mod games;
mod grimoire;
mod home;
mod ingame;
mod loadout;
mod meta;
mod plan;
mod plans;
mod pool;
mod progress;
mod queue;
mod status;
mod strategies;

pub use client::{
    ChallengeCategory, Challenges, CollectionChip, CollectionView, Conversation, Friend,
    HistoryBan, HistoryGame, HistoryPlayer, HistoryRow, HistoryTeam, HistoryView, ItemSetCard,
    LcuState, LobbyIdle, LobbyMember, LobbyOpen, LobbyPositions, LobbySearch, LobbyView,
    OwnedChampion, ProfileQueue, ProfileView, QueueChoice, QueueGroup, RunePageCard, Screen,
    SetBlock, SetChampion, SocialMe, SocialView, TopChallenge, Xp,
};
pub use data::{DataLane, DataLast, DataLastLane, DataOutcome, DataView};
pub use draft::{
    Balance, BanCard, BanSlot, Empty, Me, Member, PickAdvice, RecCard, Seals, SkinCard, SkinRow,
    Skipped, Stage, StageState, StageView, StrategyChoice, Strips, SwapButton, SwapRequest,
};
pub use games::{
    DeathRow, GameAxis, GameDeaths, GameFinding, GameImpact, GameListRow, GamePage, GameRanking,
    GamesView, LpGain, RankPlayer, RankTeam, StackEvent, TopEvent,
};
pub use grimoire::{Chip, Grimoire, GrimoireView, Tile};
pub use home::{
    AxesView, FreeCard, GoalCard, GoalOption, GoalSlot, HomeView, LastGame, LastGames, Proposal,
    RankCard, ResultRow, ResultTable,
};
pub use ingame::{
    AnalysisView, BuildBlock, BuildItem, BuildMissing, BuildPlan, BuildSkills, BuildSub, BuildView,
    CurveView, FaceDuel, FaceRow, FaceScore, FormPill, IngameIdle, IngameLive, IngameView,
    NextItem, RealityLine,
};
pub use loadout::{
    ItemBlock, LoadoutPages, LoadoutPlan, PageChoice, PagesReady, PlanReady, Rune, RunePage,
    RuneStyle, RunesPayload, SendOutcome, ShardRow, SpellOption, Unavailable,
};
pub use meta::{
    AsidePool, Duel, GeneratedChampion, GeneratedView, MetaAside, MetaCell, MetaColumn, MetaDraw,
    MetaHead, MetaLane, MetaMatrix, MetaPick, MetaRow, MetaView, SwapCardView,
};
pub use plan::{DuelView, GapCell, GapRow, IndexLine, PlanView, Rubric};
pub use plans::{PlanAddable, PlanCard, PlanChampion, PlanLane, PlanSheet, PlansView};
pub use pool::{
    PoolChampion, PoolDetail, PoolItem, PoolRole, PoolTreeView, PoolView, Portrait, TreeBlind,
    TreePayload, TreeRow,
};
pub use progress::{
    CalibrationRow, CalibrationSuggested, CalibrationView, PatternLine, ProgressRow,
    ProgressionView, QueueCard, RankBars, RankView, RoleChip, RowVerdict, VersionChip,
};
pub use queue::{FoundState, QueueState, ReadyCheck};
pub use status::{ClientStatus, Refusal};
pub use strategies::{StrategiesView, StrategyItem, StrategyLimits, StrategyOpen, StrategyWeight};
