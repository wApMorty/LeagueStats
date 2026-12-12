//! Grimoire des champions : la vue de l'overlay de pick et de ban manuel (`grimoire_view` de
//! `src/client/draft_grimoire.py`).
//!
//! Fonction pure du [`DraftSnapshot`] (champions annotés par le Live Coach : rôles, victoire prédite,
//! gain de ban) et des champions (noms français et portraits). Le tri est fixe : recommandations, puis
//! pool, puis ordre alphabétique ; recherche, rôle et pool se filtrent à l'écran.

use std::collections::{HashMap, HashSet};

use ls_domain::config::client::{GRIMOIRE_ROLE_HUES, ROLE_LABELS};
use ls_domain::view::{Chip, Empty, Grimoire, GrimoireView, Tile};
use ls_draft::snapshot::{
    DraftSnapshot, SnapshotBanAdvice, SnapshotChampion, SnapshotRecommendation,
};
use unicode_normalization::UnicodeNormalization as _;
use unicode_normalization::char::is_combining_mark;

use super::Champions;
use super::draft::{games_short, reply_name};
use super::text::{fr, signed};

/// Minuscules sans accents : la recherche ignore les accents (`plain`).
#[must_use]
pub fn plain(text: &str) -> String {
    text.nfd()
        .filter(|c| !is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase()
}

/// Champion indisponible -> raison (banni, allié, adverse, intention alliée, ton intention).
fn gone(snapshot: &DraftSnapshot, ban_mode: bool) -> HashMap<u32, &'static str> {
    let mut reasons = HashMap::new();
    let banned = snapshot
        .ally_bans
        .iter()
        .chain(&snapshot.enemy_bans)
        .chain(&snapshot.my_ban);
    for ban in banned {
        reasons.insert(ban.champion_id, "banni");
    }
    let me = snapshot.allies.iter().position(|player| player.is_local);
    for (index, player) in snapshot.allies.iter().enumerate() {
        if Some(index) == me {
            continue;
        }
        let taken = match (player.champion_id, ban_mode) {
            (0, true) => player.hover_id,
            (id, _) => id,
        };
        if taken != 0 {
            reasons.entry(taken).or_insert(if ban_mode {
                "intention alliée"
            } else {
                "allié"
            });
        }
    }
    if ban_mode {
        if let Some(hover) = me
            .map(|index| snapshot.allies[index].hover_id)
            .filter(|id| *id != 0)
        {
            reasons.entry(hover).or_insert("ton intention");
        }
    } else {
        for player in snapshot
            .enemies
            .iter()
            .filter(|player| player.champion_id != 0)
        {
            reasons.entry(player.champion_id).or_insert("adverse");
        }
    }
    reasons
}

/// Le détail de la barre basse pour un champion.
fn info(
    ban_mode: bool,
    champion: &SnapshotChampion,
    rec: Option<&SnapshotRecommendation>,
    ban: Option<&SnapshotBanAdvice>,
    in_pool: bool,
    pool: &str,
    role: &str,
) -> String {
    let win = champion.win_probability;
    if ban_mode {
        return match (ban, champion.ban_gain) {
            (Some(ban), _) => format!(
                "Gain estimé si banni : +{} pts · Ta meilleure réponse : {} ({} pts)",
                fr(ban.gain, 1),
                ban.best_response,
                signed(ban.best_response_value, 1)
            ),
            (None, Some(gain)) if gain > 0.0 => {
                format!("Gain estimé si banni : +{} pts", fr(gain, 1))
            }
            _ => "Hors des menaces identifiées pour ton pool".to_owned(),
        };
    }
    if let Some(rec) = rec {
        let shown = win.unwrap_or(rec.win_probability);
        let reply = reply_name(rec);
        let tail = if reply.is_empty() {
            String::new()
        } else {
            format!(" · réponse attendue : {reply}")
        };
        return format!(
            "Victoire prédite {} % · {} games{tail}",
            fr(shown * 100.0, 1),
            games_short(rec.games)
        );
    }
    let model = |note: &str| {
        win.map_or(String::new(), |win| {
            format!(" · victoire prédite {} %{note}", fr(win * 100.0, 1))
        })
    };
    if in_pool {
        let where_ = if role.is_empty() {
            String::new()
        } else {
            format!(" en {role}")
        };
        format!(
            "Pool {pool} · sans données exploitables{where_}{}",
            model(" (modèle seul)")
        )
    } else {
        format!(
            "Hors pool{}",
            model(" (modèle seul, sans historique perso)")
        )
    }
}

/// L'overlay : tuiles triées, puces de rôle, libellés selon le mode (ban ou pick).
#[must_use]
#[allow(
    clippy::too_many_lines,
    reason = "le miroir de `grimoire_view` du Python, un bloc par clé de la vue"
)]
pub fn grimoire_view(snapshot: Option<&DraftSnapshot>, champions: &Champions) -> GrimoireView {
    let Some(snapshot) = snapshot else {
        return GrimoireView::Empty(Empty::VIEW);
    };
    let ban_mode = snapshot.kind.as_deref() == Some("ban");
    let reasons = gone(snapshot, ban_mode);
    let recs: HashMap<u32, &SnapshotRecommendation> = snapshot
        .recommendations
        .iter()
        .filter_map(|rec| Some((rec.champion_id.filter(|id| *id != 0)?, rec)))
        .collect();
    let bans: HashMap<u32, &SnapshotBanAdvice> = snapshot
        .ban_advice
        .iter()
        .filter_map(|ban| Some((ban.champion_id.filter(|id| *id != 0)?, ban)))
        .collect();
    let pool: HashSet<String> = snapshot
        .pool
        .iter()
        .map(|name| name.to_lowercase())
        .collect();
    let pool_name = snapshot
        .pool_name
        .as_deref()
        .filter(|name| !name.is_empty())
        .unwrap_or("personnelle");
    let role = snapshot
        .local_role
        .and_then(|role| ROLE_LABELS.iter().find(|(key, _)| *key == role.as_str()))
        .map_or("", |(_, label)| *label);
    let versus = snapshot
        .versus
        .as_deref()
        .filter(|versus| !versus.is_empty());

    let mut tiles: Vec<Tile> = snapshot
        .champions
        .iter()
        .map(|champion| {
            let id = champion.champion_id;
            let name = champions
                .known_name(i64::from(id))
                .unwrap_or(&champion.champion)
                .to_owned();
            let in_pool = pool.contains(&champion.champion.to_lowercase());
            let (rec, ban) = (recs.get(&id).copied(), bans.get(&id).copied());
            let reason = reasons.get(&id).copied().unwrap_or("");
            let (rank, meta, tone) = if ban_mode {
                let gain = champion.ban_gain;
                let meta = if reason.is_empty() {
                    match (ban, gain) {
                        (Some(ban), _) => format!("+{} pts", fr(ban.gain, 1)),
                        (None, Some(gain)) if gain > 0.0 => format!("+{} pts", fr(gain, 1)),
                        _ => String::new(),
                    }
                } else {
                    reason.to_owned()
                };
                (
                    u8::from(ban.is_none()),
                    meta,
                    if reason.is_empty() { "ban" } else { "gone" },
                )
            } else {
                let win = champion.win_probability;
                let meta = if reason.is_empty() {
                    match (win, in_pool) {
                        (Some(win), _) => format!("{} %", fr(win * 100.0, 1)),
                        (None, true) => "pool".to_owned(),
                        (None, false) => String::new(),
                    }
                } else {
                    reason.to_owned()
                };
                let tone = match (reason.is_empty(), win.is_some()) {
                    (false, _) => "gone",
                    (true, true) => "win",
                    (true, false) => "pool",
                };
                let rank = if rec.is_some() {
                    0
                } else if in_pool {
                    1
                } else {
                    2
                };
                (rank, meta, tone)
            };
            Tile {
                id,
                img: champions.image(i64::from(id)),
                search: format!("{} {}", plain(&name), plain(&champion.champion)),
                roles: champion
                    .roles
                    .iter()
                    .map(AsRef::as_ref)
                    .collect::<Vec<&str>>()
                    .join(" "),
                pool: in_pool,
                rank,
                gone: reason.to_owned(),
                marked: rank == 0,
                meta,
                tone: tone.to_owned(),
                info: info(ban_mode, champion, rec, ban, in_pool, pool_name, role),
                tip: if reason.is_empty() {
                    name.clone()
                } else {
                    format!("{name} : {reason}")
                },
                name,
            }
        })
        .collect();
    tiles.sort_by_cached_key(|tile| (tile.rank, plain(&tile.name)));
    let first = tiles.iter().find(|tile| tile.gone.is_empty()).cloned();
    let default_role = snapshot
        .local_role
        .map_or("all", |role| role.as_str())
        .to_owned();
    let kicker = if ban_mode {
        "Ban · un par joueur · bans adverses révélés ensuite".to_owned()
    } else {
        format!(
            "Pick{}{}",
            if role.is_empty() {
                String::new()
            } else {
                format!(" · {role}")
            },
            versus.map_or(String::new(), |versus| format!(" contre {versus}")),
        )
    };
    GrimoireView::Full(Box::new(Grimoire {
        empty: false,
        mode: if ban_mode { "ban" } else { "pick" }.to_owned(),
        kicker,
        verb: if ban_mode { "bannir" } else { "verrouiller" }.to_owned(),
        pool_label: format!("Pool {pool_name} uniquement"),
        chips: GRIMOIRE_ROLE_HUES
            .iter()
            .map(|(key, label, hue)| Chip {
                key: (*key).to_owned(),
                label: (*label).to_owned(),
                hue: *hue,
            })
            .collect(),
        default_role,
        tiles,
        first,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_recherche_ignore_les_accents_et_la_casse() {
        assert_eq!(plain("Élise"), "elise");
        assert_eq!(plain("Kai'Sa"), "kai'sa");
    }
}
