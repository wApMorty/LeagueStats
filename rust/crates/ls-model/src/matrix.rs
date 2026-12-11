//! Référentiel en mémoire (SPEC-64 §3, approche A) : champions, parts de postes, matchups et
//! synergies chargés une fois depuis la base, puis lus sans I/O. Chaque accesseur reproduit une
//! requête du Python (`src/repositories/`), citée dans sa doc, filtres et agrégation compris.
//!
//! Ordre : lignes triées par `(champion, pair, poste dans l'ordre de Role::ALL)`, champions par
//! identifiant croissant (décision 5 du plan : le Python suit l'ordre de `rowid` de sa base).

use std::collections::{BTreeMap, HashMap};

use ls_db::Db;
use ls_db::repo::reference::{
    ChampionRoleRow, ChampionRow, MatchupRow, SynergyRow, list_champion_roles, list_champions,
    list_matchups, list_synergies,
};
use ls_domain::config::MIN_PICKRATE;
use ls_domain::config::analysis::{MIN_MATCHUP_GAMES, MIN_SYNERGY_GAMES, MIN_SYNERGY_PICKRATE};
use ls_domain::{ChampionId, Role};

use crate::ModelError;
use crate::aggregate::{PairStats, aggregate, aggregate_pairs_with_games, weighted_delta2};
use crate::stats::py_sum;

/// Une ligne de `matchups` ou de `synergies` : `peer` est l'adversaire ou l'allié.
#[derive(Debug, Clone, PartialEq)]
pub struct RawPair {
    /// Champion mesuré.
    pub champion: ChampionId,
    /// Adversaire (matchups) ou allié (synergies).
    pub peer: ChampionId,
    /// Poste de la ligne.
    pub role: Role,
    /// Taux de victoire, en %.
    pub winrate: f64,
    /// Premier delta.
    pub delta1: f64,
    /// Second delta, en points de winrate.
    pub delta2: f64,
    /// Taux de pick, en %.
    pub pickrate: f64,
    /// Nombre de parties.
    pub games: i64,
}

/// `(delta2 pondéré, games)` par paire `(champion, pair)`, comme les tables `*_bulk` du Python.
pub type PairTable = HashMap<(ChampionId, ChampionId), (f64, i64)>;

/// Référentiel chargé en mémoire.
#[derive(Debug, Clone, Default)]
pub struct MatchupMatrix {
    names: BTreeMap<ChampionId, String>,
    by_name: HashMap<String, ChampionId>,
    roles: BTreeMap<ChampionId, BTreeMap<Role, f64>>,
    matchups: Vec<RawPair>,
    synergies: Vec<RawPair>,
}

fn champion_id(value: i64) -> Result<ChampionId, ModelError> {
    u32::try_from(value)
        .map(ChampionId)
        .map_err(|_| ModelError::InvalidRow(format!("identifiant de champion invalide : {value}")))
}

fn role(value: &str) -> Result<Role, ModelError> {
    value
        .parse()
        .map_err(|e| ModelError::InvalidRow(format!("{e}")))
}

fn role_index(role: Role) -> usize {
    Role::ALL.iter().position(|r| *r == role).unwrap_or(0)
}

fn sort_pairs(rows: &mut [RawPair]) {
    rows.sort_by_key(|r| (r.champion, r.peer, role_index(r.role)));
}

impl MatchupMatrix {
    /// Charge le référentiel de `db` (champions, postes, matchups, synergies).
    ///
    /// # Errors
    ///
    /// Erreur de lecture, ou ligne hors domaine (identifiant négatif, poste inconnu).
    pub async fn load(db: &Db) -> Result<Self, ModelError> {
        let champions = list_champions(db).await?;
        let roles = list_champion_roles(db).await?;
        let matchups = list_matchups(db).await?;
        let synergies = list_synergies(db).await?;
        Self::from_db_rows(&champions, &roles, &matchups, &synergies)
    }

    /// Construit la matrice depuis les lignes des dépôts.
    ///
    /// # Errors
    ///
    /// Ligne hors domaine (identifiant négatif, poste inconnu).
    pub fn from_db_rows(
        champions: &[ChampionRow],
        roles: &[ChampionRoleRow],
        matchups: &[MatchupRow],
        synergies: &[SynergyRow],
    ) -> Result<Self, ModelError> {
        let champions = champions
            .iter()
            .map(|c| Ok((champion_id(c.id)?, c.name.clone())))
            .collect::<Result<Vec<_>, ModelError>>()?;
        let roles = roles
            .iter()
            .map(|r| Ok((champion_id(r.champion_id)?, role(&r.role)?, r.share)))
            .collect::<Result<Vec<_>, ModelError>>()?;
        let pair = |champion: i64, peer: i64, r: &str, stats: [f64; 4], games: i64| {
            Ok(RawPair {
                champion: champion_id(champion)?,
                peer: champion_id(peer)?,
                role: role(r)?,
                winrate: stats[0],
                delta1: stats[1],
                delta2: stats[2],
                pickrate: stats[3],
                games,
            })
        };
        let matchups = matchups
            .iter()
            .map(|m| {
                pair(
                    m.champion_id,
                    m.enemy_id,
                    &m.role,
                    [m.winrate, m.delta1, m.delta2, m.pickrate],
                    m.games,
                )
            })
            .collect::<Result<Vec<_>, ModelError>>()?;
        let synergies = synergies
            .iter()
            .map(|s| {
                pair(
                    s.champion_id,
                    s.ally_id,
                    &s.role,
                    [s.winrate, s.delta1, s.delta2, s.pickrate],
                    s.games,
                )
            })
            .collect::<Result<Vec<_>, ModelError>>()?;
        Ok(Self::from_rows(champions, roles, matchups, synergies))
    }

    /// Construit la matrice depuis des valeurs déjà typées (tests synthétiques).
    #[must_use]
    pub fn from_rows(
        champions: Vec<(ChampionId, String)>,
        roles: Vec<(ChampionId, Role, f64)>,
        mut matchups: Vec<RawPair>,
        mut synergies: Vec<RawPair>,
    ) -> Self {
        sort_pairs(&mut matchups);
        sort_pairs(&mut synergies);
        let by_name = champions
            .iter()
            .map(|(id, name)| (name.to_ascii_lowercase(), *id))
            .collect();
        let mut role_map: BTreeMap<ChampionId, BTreeMap<Role, f64>> = BTreeMap::new();
        for (id, role, share) in roles {
            role_map.entry(id).or_default().insert(role, share);
        }
        MatchupMatrix {
            names: champions.into_iter().collect(),
            by_name,
            roles: role_map,
            matchups,
            synergies,
        }
    }

    /// Champions, par identifiant croissant (`get_all_champion_names`).
    pub fn champions(&self) -> impl Iterator<Item = (ChampionId, &str)> {
        self.names.iter().map(|(id, name)| (*id, name.as_str()))
    }

    /// Nom affiché d'un champion.
    #[must_use]
    pub fn name(&self, id: ChampionId) -> Option<&str> {
        self.names.get(&id).map(String::as_str)
    }

    /// Identifiant d'un nom, casse ASCII ignorée (`name = ? COLLATE NOCASE`).
    #[must_use]
    pub fn id_of(&self, name: &str) -> Option<ChampionId> {
        self.by_name.get(&name.to_ascii_lowercase()).copied()
    }

    /// Lignes brutes de `matchups`, triées.
    #[must_use]
    pub fn raw_matchups(&self) -> &[RawPair] {
        &self.matchups
    }

    /// Lignes brutes de `synergies`, triées.
    #[must_use]
    pub fn raw_synergies(&self) -> &[RawPair] {
        &self.synergies
    }

    fn rows_of(
        rows: &[RawPair],
        champion: ChampionId,
        role: Option<Role>,
    ) -> impl Iterator<Item = &RawPair> {
        let start = rows.partition_point(|r| r.champion < champion);
        rows[start..]
            .iter()
            .take_while(move |r| r.champion == champion)
            .filter(move |r| role.is_none_or(|wanted| r.role == wanted))
    }

    /// Matchups de `champion`, agrégés par adversaire (`get_champion_matchups_by_name` :
    /// `pickrate > MIN_PICKRATE`, filtre de poste facultatif).
    #[must_use]
    pub fn matchups_of(&self, champion: ChampionId, role: Option<Role>) -> Vec<PairStats> {
        aggregate(
            Self::rows_of(&self.matchups, champion, role).filter(|r| r.pickrate > MIN_PICKRATE),
            |r| r.peer,
        )
    }

    /// Matchups de `champion` au format draft (`get_champion_matchups_for_draft` converti par
    /// `MatchupCache._convert_draft_matchups_to_standard`) : `winrate = 50`, `delta1 = 0`.
    #[must_use]
    pub fn matchups_for_draft(&self, champion: ChampionId, role: Option<Role>) -> Vec<PairStats> {
        let mut out = self.matchups_of(champion, role);
        for m in &mut out {
            m.winrate = 50.0;
            m.delta1 = 0.0;
        }
        out
    }

    /// Champions qui pickent contre `champion`, agrégés par pickeur
    /// (`get_reverse_matchups_for_draft` : `pickrate >= MIN_PICKRATE`, `games >= MIN_MATCHUP_GAMES`) ;
    /// `delta2` est celui du pickeur. Format draft (`winrate = 50`, `delta1 = 0`).
    #[must_use]
    pub fn reverse_matchups_for_draft(
        &self,
        champion: ChampionId,
        role: Option<Role>,
    ) -> Vec<PairStats> {
        let mut out = aggregate(
            self.matchups.iter().filter(|r| {
                r.peer == champion
                    && role.is_none_or(|wanted| r.role == wanted)
                    && r.pickrate >= MIN_PICKRATE
                    && r.games >= MIN_MATCHUP_GAMES
            }),
            |r| r.champion,
        );
        for m in &mut out {
            m.winrate = 50.0;
            m.delta1 = 0.0;
        }
        out
    }

    /// `delta2` pondéré de `champion` contre `enemy` (`get_matchup_delta2` : `pickrate >=
    /// MIN_PICKRATE`, `games >= MIN_MATCHUP_GAMES`) ; `None` sans ligne retenue.
    #[must_use]
    pub fn delta2(
        &self,
        champion: ChampionId,
        enemy: ChampionId,
        role: Option<Role>,
    ) -> Option<f64> {
        let rows: Vec<(f64, i64)> = Self::rows_of(&self.matchups, champion, role)
            .filter(|r| {
                r.peer == enemy && r.pickrate >= MIN_PICKRATE && r.games >= MIN_MATCHUP_GAMES
            })
            .map(|r| (r.delta2, r.games))
            .collect();
        weighted_delta2(&rows)
    }

    /// Table des matchups (`get_all_matchups_bulk(lane, with_games=True)` : `pickrate >=
    /// MIN_PICKRATE`, `games >= MIN_MATCHUP_GAMES`).
    #[must_use]
    pub fn pair_table(&self, role: Option<Role>) -> PairTable {
        aggregate_pairs_with_games(self.matchups.iter().filter(|r| {
            role.is_none_or(|wanted| r.role == wanted)
                && r.pickrate >= MIN_PICKRATE
                && r.games >= MIN_MATCHUP_GAMES
        }))
    }

    /// Table des synergies (`get_all_synergies_bulk(lane, with_games=True)` : `pickrate >=
    /// MIN_SYNERGY_PICKRATE`, `games >= MIN_SYNERGY_GAMES`).
    #[must_use]
    pub fn synergy_pair_table(&self, role: Option<Role>) -> PairTable {
        aggregate_pairs_with_games(self.synergies.iter().filter(|r| {
            role.is_none_or(|wanted| r.role == wanted)
                && r.pickrate >= MIN_SYNERGY_PICKRATE
                && r.games >= MIN_SYNERGY_GAMES
        }))
    }

    /// Synergies de `champion`, agrégées par allié (`get_champion_synergies_by_name` :
    /// `pickrate > MIN_SYNERGY_PICKRATE`).
    #[must_use]
    pub fn synergies_of(&self, champion: ChampionId, role: Option<Role>) -> Vec<PairStats> {
        aggregate(
            Self::rows_of(&self.synergies, champion, role)
                .filter(|r| r.pickrate > MIN_SYNERGY_PICKRATE),
            |r| r.peer,
        )
    }

    /// `(champion, winrate en %, games)` par champion ayant des parties sur `role` (`None` : toutes
    /// lanes), par identifiant croissant (`get_lane_winrates` : `SUM(winrate·games) / SUM(games)`,
    /// `HAVING SUM(games) > 0`).
    #[must_use]
    pub fn lane_winrates(&self, role: Option<Role>) -> Vec<(ChampionId, f64, i64)> {
        let mut grouped: BTreeMap<ChampionId, Vec<&RawPair>> = BTreeMap::new();
        for row in self
            .matchups
            .iter()
            .filter(|r| role.is_none_or(|wanted| r.role == wanted))
        {
            grouped.entry(row.champion).or_default().push(row);
        }
        grouped
            .into_iter()
            .filter_map(|(id, rows)| {
                let games: i64 = rows.iter().map(|r| r.games).sum();
                #[allow(clippy::cast_precision_loss)]
                let winrate =
                    py_sum(rows.iter().map(|r| r.winrate * r.games as f64)) / games as f64;
                (games > 0).then_some((id, winrate, games))
            })
            .collect()
    }

    /// Parts de postes (en %) par champion (`get_all_champion_lane_distributions`) : celles de
    /// `champion_roles`, sinon, pour un champion absent, le volume de ses matchups par poste
    /// ramené à 100. Un champion sans aucune donnée est absent.
    #[must_use]
    pub fn lane_distributions(&self) -> BTreeMap<ChampionId, BTreeMap<Role, f64>> {
        let mut out = self.roles.clone();
        let mut fallback: BTreeMap<ChampionId, BTreeMap<Role, i64>> = BTreeMap::new();
        for row in &self.matchups {
            *fallback
                .entry(row.champion)
                .or_default()
                .entry(row.role)
                .or_default() += row.games;
        }
        for (id, lanes) in fallback {
            if out.contains_key(&id) {
                continue;
            }
            let total: i64 = lanes.values().sum();
            if total != 0 {
                #[allow(clippy::cast_precision_loss)]
                let shares = lanes
                    .into_iter()
                    .map(|(role, games)| (role, games as f64 / total as f64 * 100.0))
                    .collect();
                out.insert(id, shares);
            }
        }
        out
    }
}
