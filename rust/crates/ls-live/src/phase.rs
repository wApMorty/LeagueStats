//! Phase gameflow du client (`draft/phase_tracker.py`, SPEC-25). Lue par requête à chaque tour : le
//! WebSocket ne sert qu'à l'interface.

use ls_domain::config::lcu::{OUTCOME_TRIGGER_PHASES, PHASE_KINDS, PHASE_STALE_S};

use crate::clock::Clock;

/// Famille d'une phase du client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhaseKind {
    /// Client fermé ou muet.
    Closed,
    /// Accueil ou lobby.
    Idle,
    /// File, ou partie trouvée.
    Queue,
    /// Champ select.
    Draft,
    /// Partie en cours.
    Game,
    /// Fin de partie.
    Post,
    /// Lancement raté.
    Error,
    /// Phase absente de la table.
    Unknown,
}

impl PhaseKind {
    /// Famille d'une phase brute du client (`kind_of`).
    #[must_use]
    pub fn of(phase: Option<&str>) -> Self {
        let Some(phase) = phase else {
            return Self::Closed;
        };
        if OUTCOME_TRIGGER_PHASES.contains(&phase) {
            return Self::Post;
        }
        match PHASE_KINDS.iter().find(|(name, _)| *name == phase) {
            Some((_, "idle")) => Self::Idle,
            Some((_, "queue")) => Self::Queue,
            Some((_, "draft")) => Self::Draft,
            Some((_, "game")) => Self::Game,
            Some((_, "error")) => Self::Error,
            _ => Self::Unknown,
        }
    }
}

/// La phase courante.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhaseInfo {
    /// Chaîne brute du client ; `None` : client fermé ou phase non confirmée.
    pub phase: Option<String>,
    /// Sa famille.
    pub kind: PhaseKind,
    /// Entrée dans la phase, en ms depuis l'époque Unix.
    pub since_ms: i64,
}

impl PhaseInfo {
    /// Client fermé depuis `since_ms`.
    #[must_use]
    pub fn closed(since_ms: i64) -> Self {
        Self {
            phase: None,
            kind: PhaseKind::Closed,
            since_ms,
        }
    }
}

/// Suit la phase et numérote les drafts.
#[derive(Debug)]
pub struct PhaseTracker {
    clock: Clock,
    current: PhaseInfo,
    confirmed_ms: Option<i64>,
    draft_episode: u64,
}

impl PhaseTracker {
    /// Suivi neuf, client supposé fermé.
    #[must_use]
    pub fn new(clock: Clock) -> Self {
        let current = PhaseInfo::closed(clock.now_ms());
        Self {
            clock,
            current,
            confirmed_ms: None,
            draft_episode: 0,
        }
    }

    /// La phase courante.
    #[must_use]
    pub fn current(&self) -> &PhaseInfo {
        &self.current
    }

    /// Numéro de la draft en cours : +1 à chaque entrée en champ select depuis une phase connue d'une
    /// autre famille. Ni la première lecture ni un trou du client ne comptent : une draft ne se réarme
    /// pas parce que la phase s'est perdue.
    #[must_use]
    pub fn draft_episode(&self) -> u64 {
        self.draft_episode
    }

    /// Une lecture de la phase (`None` : pas de réponse) ; vrai si la phase a changé. Une lecture sans
    /// réponse n'efface pas une phase confirmée depuis moins de `PHASE_STALE_S`.
    pub fn observe(&mut self, phase: Option<&str>) -> bool {
        let now = self.clock.now_ms();
        if phase.is_some() {
            self.confirmed_ms = Some(now);
        } else if self
            .confirmed_ms
            .is_some_and(|at| self.clock.elapsed_s(at) < PHASE_STALE_S)
        {
            return false;
        }
        if phase == self.current.phase.as_deref() {
            return false;
        }
        let kind = PhaseKind::of(phase);
        let old = self.current.kind;
        if kind == PhaseKind::Draft && old != PhaseKind::Closed && old != PhaseKind::Draft {
            self.draft_episode += 1;
        }
        if kind == PhaseKind::Unknown {
            tracing::info!("[INFO] Phase gameflow inconnue : {}", phase.unwrap_or(""));
        }
        self.current = PhaseInfo {
            phase: phase.map(str::to_owned),
            kind,
            since_ms: now,
        };
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tracker() -> (PhaseTracker, Clock) {
        let clock = Clock::manual(1_000_000);
        (PhaseTracker::new(clock.clone()), clock)
    }

    #[test]
    fn familles_des_phases() {
        for (phase, kind) in [
            (None, PhaseKind::Closed),
            (Some("None"), PhaseKind::Idle),
            (Some("Matchmaking"), PhaseKind::Queue),
            (Some("ReadyCheck"), PhaseKind::Queue),
            (Some("ChampSelect"), PhaseKind::Draft),
            (Some("Reconnect"), PhaseKind::Game),
            (Some("PreEndOfGame"), PhaseKind::Post),
            (Some("TerminatedInError"), PhaseKind::Error),
            (Some("CheckedIntoTournament"), PhaseKind::Unknown),
        ] {
            assert_eq!(PhaseKind::of(phase), kind, "{phase:?}");
        }
    }

    #[test]
    fn episode_a_chaque_entree_en_draft_depuis_une_phase_connue() {
        let (mut t, _) = tracker();
        assert!(t.observe(Some("ChampSelect")));
        assert_eq!(t.draft_episode(), 0, "la première lecture ne compte pas");
        assert!(!t.observe(Some("ChampSelect")));
        t.observe(Some("Matchmaking"));
        t.observe(Some("ChampSelect"));
        assert_eq!(t.draft_episode(), 1, "esquive puis nouvelle draft");
    }

    #[test]
    fn un_trou_du_client_ne_rearme_pas_la_draft() {
        let (mut t, clock) = tracker();
        t.observe(Some("Lobby"));
        t.observe(Some("ChampSelect"));
        assert_eq!(t.draft_episode(), 1);
        clock.advance(9_900);
        assert!(!t.observe(None), "encore confirmée");
        assert_eq!(t.current().phase.as_deref(), Some("ChampSelect"));
        clock.advance(100);
        assert!(t.observe(None), "périmée à 10 s");
        assert_eq!(t.current().kind, PhaseKind::Closed);
        assert!(!t.observe(None));
        t.observe(Some("ChampSelect"));
        assert_eq!(t.draft_episode(), 1);
    }

    #[test]
    fn heure_d_entree_dans_la_phase() {
        let (mut t, clock) = tracker();
        t.observe(Some("Lobby"));
        clock.advance(2_500);
        t.observe(Some("Lobby"));
        assert_eq!(t.current().since_ms, 1_000_000);
        t.observe(Some("Matchmaking"));
        assert_eq!(t.current().since_ms, 1_002_500);
    }
}
