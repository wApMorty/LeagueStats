//! La draft : l'état du bus devient ce que l'écran dessine (`stage_view` de `src/client/draft_view.py`).
//!
//! Fonctions pures : le [`DraftSnapshot`] et les champions entrent, la vue de [`ls_domain::view`] sort,
//! aux mêmes valeurs que le dictionnaire du Python (sonde de parité `client_draft`), sauf le conseil
//! d'échange de place, propre au Rust.

use std::collections::{BTreeMap, HashMap};
use std::hash::{DefaultHasher, Hash as _, Hasher as _};

use ls_domain::Role;
use ls_domain::config::client::{
    DRAFT_ALLY_BRANCHES, DRAFT_BAN_HUES, DRAFT_CENTER, DRAFT_PART_LABELS, DRAFT_PHASE_ADVICE,
    DRAFT_PHASE_TITLES, DRAFT_PORTRAIT, DRAFT_REC_COUNT, DRAFT_REC_HUES, DRAFT_STAR,
    POOL_ROLE_LABELS, ROLE_LABELS,
};
use ls_domain::view::{
    Balance, BanCard, BanSlot, Empty, Me, Member, PickAdvice, RecCard, Seals, SkinCard, SkinRow,
    Skipped, Stage, StageState, StageView, StrategyChoice, Strips, SwapButton, SwapRequest,
};
use ls_draft::pick_advice::BestSwap;
use ls_draft::roles::RoleSource;
use ls_draft::snapshot::{
    DraftSnapshot, SnapshotBan, SnapshotPlayer, SnapshotRecommendation, SnapshotSwap,
};

use super::Champions;
use super::text::{fr, signed};

const SWAP_NAMES: [(&str, &str); 2] = [("pick_order", "ordre"), ("position", "rôle")];
const SIDE_LABELS: [(&str, &str); 2] = [("blue", "bleu"), ("red", "rouge")];

/// Un skin du champion verrouillé, tel que le client `LoL` le liste.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skin {
    /// Identifiant du skin.
    pub id: i64,
    /// Numéro dans Data Dragon.
    pub num: i64,
    /// Nom.
    pub name: String,
    /// Skin de base.
    pub base: bool,
    /// Possédé.
    pub owned: bool,
}

/// Libellé d'une clé dans une table `(clé, libellé)`.
fn lookup(table: &[(&'static str, &'static str)], key: &str) -> Option<&'static str> {
    table
        .iter()
        .find_map(|(known, label)| (*known == key).then_some(*label))
}

/// Libellé court d'un poste ; `None` sans poste.
fn role_label(role: Option<Role>) -> Option<&'static str> {
    role.and_then(|role| lookup(&ROLE_LABELS, role.as_str()))
}

/// Un texte non vide (`a or b` du Python).
fn filled(text: Option<&String>) -> Option<&str> {
    text.map(String::as_str).filter(|text| !text.is_empty())
}

/// « 651,9k » : le nombre de parties abrégé (`games_short`) ; « — » sans nombre.
pub(super) fn games_short(games: Option<i64>) -> String {
    match games {
        None => "—".to_owned(),
        #[allow(
            clippy::cast_precision_loss,
            reason = "un nombre de parties tient dans f64"
        )]
        Some(games) if games >= 1000 => format!("{}k", fr(games as f64 / 1000.0, 1)),
        Some(games) => games.to_string(),
    }
}

/// « 91 696 » : espace entre les milliers (`format_games_count`).
pub(crate) fn games_count(games: i64) -> String {
    let digits = games.unsigned_abs().to_string();
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(' ');
        }
        grouped.push(digit);
    }
    if games < 0 {
        grouped.insert(0, '-');
    }
    grouped
}

/// Empreinte courte d'une donnée : l'écran recharge la page de runes dès qu'elle change.
fn signature(value: &serde_json::Value) -> String {
    let mut hasher = DefaultHasher::new();
    value.to_string().hash(&mut hasher);
    format!("{:08x}", hasher.finish() & 0xffff_ffff)
}

/// Rang du poste dans l'ordre des voies ; après les cinq sans poste.
fn role_rank(role: Option<Role>) -> usize {
    role.and_then(|role| Role::ALL.iter().position(|known| *known == role))
        .unwrap_or(Role::ALL.len())
}

fn round1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

fn branch_point(branch: usize) -> (f64, f64) {
    let (x, y) = DRAFT_STAR[branch];
    (
        round1(DRAFT_CENTER + x - DRAFT_PORTRAIT / 2.0),
        round1(DRAFT_CENTER + y - DRAFT_PORTRAIT / 2.0),
    )
}

fn status(player: &SnapshotPlayer, kind: Option<&str>) -> String {
    let ally = player.team == "ally";
    if kind == Some("ban") {
        return if ally { "intention" } else { "en attente" }.to_owned();
    }
    if player.champion_id != 0 {
        if ally {
            return "verrouillé".to_owned();
        }
        return match (player.role_source, player.role_confidence) {
            (Some(RoleSource::User), _) => "forcé".to_owned(),
            (Some(RoleSource::Inferred), Some(confidence)) if confidence != 0.0 => {
                format!("déduit {} %", (confidence * 100.0).round_ties_even())
            }
            _ => "choisi".to_owned(),
        };
    }
    if player.hover_id != 0 {
        "survol"
    } else {
        "à choisir"
    }
    .to_owned()
}

/// Le conseil d'échange de place : « Top côté bleu, n° 1 : demande l'échange à l'ADC (n° 4) », ou garder
/// sa place.
fn pick_advice_view(snapshot: &DraftSnapshot) -> Option<PickAdvice> {
    let advice = snapshot.pick_advice.as_ref()?;
    let lane = lookup(&POOL_ROLE_LABELS, &advice.lane).unwrap_or(&advice.lane);
    let side = lookup(&SIDE_LABELS, &advice.side).unwrap_or(&advice.side);
    let what = advice
        .best
        .as_ref()
        .map_or_else(|| "garde ta place".to_owned(), best_swap_text);
    Some(PickAdvice {
        text: format!("{lane} côté {side}, n° {} : {what}", advice.current),
    })
}

/// L'échange conseillé, à demander ou déjà en cours : « demande l'échange à l'ADC (n° 4) ».
fn best_swap_text(best: &BestSwap) -> String {
    let label = lookup(&POOL_ROLE_LABELS, &best.lane).unwrap_or(&best.lane);
    let (to, from) = if best.lane == "bottom" {
        (format!("à l'{label}"), format!("de l'{label}"))
    } else {
        (format!("au {label}"), format!("du {label}"))
    };
    let rank = best.rank;
    match best.state.as_str() {
        "SENT" => format!("échange demandé {to} (n° {rank})"),
        "RECEIVED" => format!("accepte l'échange {from} (n° {rank})"),
        _ => format!("demande l'échange {to} (n° {rank})"),
    }
}

/// Le gain chiffré du coach de chaque cellule, pour l'échange de rôle.
fn position_gains(snapshot: &DraftSnapshot) -> HashMap<i64, f64> {
    snapshot
        .swap_advice
        .iter()
        .filter(|advice| advice.kind == "position")
        .map(|advice| (advice.cell_id, advice.gain_pts))
        .collect()
}

/// Par cellule alliée, les boutons d'échange à poser sur sa légende (SPEC-24 tâche 104).
fn swap_buttons(snapshot: &DraftSnapshot) -> HashMap<Option<i64>, Vec<SwapButton>> {
    let gains = position_gains(snapshot);
    let best = snapshot
        .pick_advice
        .as_ref()
        .and_then(|advice| advice.best.as_ref());
    let mut buttons: HashMap<Option<i64>, Vec<SwapButton>> = HashMap::new();
    for swap in &snapshot.swaps {
        let Some(name) = lookup(&SWAP_NAMES, &swap.kind) else {
            continue;
        };
        let position = swap.kind == "position";
        let gain = swap
            .cell_id
            .filter(|_| position)
            .and_then(|cell| gains.get(&cell).copied());
        let (label, title, action, advised) = match swap.state.as_str() {
            "AVAILABLE" => {
                let advised_here = best
                    .filter(|best| swap.kind == "pick_order" && swap.cell_id == Some(best.cell_id));
                if let Some(best) = advised_here {
                    let title = format!(
                        "Te donne le n° {}, le meilleur échange pour l'équipe",
                        best.rank
                    );
                    ("⇄ ordre · conseillé".to_owned(), title, "request", true)
                } else {
                    let label = format!("⇄ {name}")
                        + &gain.map_or(String::new(), |gain| format!(" {} pts", signed(gain, 1)));
                    let title = format!("Demander l'échange de {name}")
                        + &gain.map_or(String::new(), |gain| {
                            format!(
                                " : le modèle estime {} pts de victoire prédite",
                                signed(gain, 1)
                            )
                        });
                    (label, title, "request", false)
                }
            }
            "SENT" => (
                format!("✕ {name}"),
                format!("Annuler ma demande d'échange de {name}"),
                "cancel",
                false,
            ),
            _ => continue,
        };
        buttons.entry(swap.cell_id).or_default().push(SwapButton {
            kind: swap.kind.clone(),
            action: action.to_owned(),
            state: swap.state.to_lowercase(),
            label,
            title,
            advised,
        });
    }
    buttons
}

/// Les demandes d'échange reçues, pour le bandeau : qui, quel échange, à accepter ou refuser.
fn swap_requests(snapshot: &DraftSnapshot) -> Vec<SwapRequest> {
    let players: HashMap<Option<i64>, &SnapshotPlayer> = snapshot
        .allies
        .iter()
        .map(|player| (player.cell_id, player))
        .collect();
    let mine = snapshot.allies.iter().find(|player| player.is_local);
    let gains = position_gains(snapshot);
    let effects = snapshot
        .pick_advice
        .as_ref()
        .map(|advice| &advice.request_effects);
    let received = |swap: &&SnapshotSwap| swap.state == "RECEIVED";
    snapshot
        .swaps
        .iter()
        .filter(received)
        .map(|swap| {
            let who = players.get(&swap.cell_id).copied();
            let name = who
                .and_then(|who| filled(who.champion.as_ref()))
                .or_else(|| who.and_then(|who| filled(who.hover.as_ref())))
                .or_else(|| who.and_then(|who| role_label(who.role)))
                .unwrap_or("Un allié");
            let mut detail = if swap.kind == "pick_order" {
                let theirs = who.and_then(|who| who.pick_order).filter(|n| *n != 0);
                let ours = mine.and_then(|mine| mine.pick_order).filter(|n| *n != 0);
                match (theirs, ours) {
                    (Some(theirs), Some(ours)) => {
                        format!("son ordre de pick (n° {theirs} contre ton n° {ours})")
                    }
                    _ => "son ordre de pick".to_owned(),
                }
            } else {
                "vos rôles".to_owned()
            };
            let gain = swap
                .cell_id
                .filter(|_| swap.kind == "position")
                .and_then(|cell| gains.get(&cell).copied());
            let effect = swap
                .cell_id
                .filter(|_| swap.kind == "pick_order")
                .and_then(|cell| effects?.get(&cell));
            match effect.map(|effect| &**effect) {
                Some("gain") => detail += " · profite à l'équipe",
                Some("loss") => detail += " · dessert l'équipe",
                Some("same_turn") => detail += " · vous choisissez au même tour",
                _ => {}
            }
            SwapRequest {
                kind: swap.kind.clone(),
                cell_id: swap.cell_id,
                text: format!("{name} te propose d'échanger {detail}"),
                gain: gain.map(|gain| {
                    format!(
                        "Le modèle estime {} pts de victoire prédite",
                        signed(gain, 1)
                    )
                }),
            }
        })
        .collect()
}

fn member(
    player: &SnapshotPlayer,
    branch: usize,
    champions: &Champions,
    kind: Option<&str>,
    delay: u32,
    swap: Vec<SwapButton>,
) -> Member {
    let (left, top) = branch_point(branch);
    let hover_id = player.hover_id;
    let shown = if player.champion_id == 0 {
        hover_id
    } else {
        player.champion_id
    };
    let foe_hidden = player.team == "enemy" && (kind == Some("ban") || player.champion_id == 0);
    let name = if foe_hidden && kind == Some("ban") {
        "Inconnu"
    } else {
        filled(player.champion.as_ref())
            .or_else(|| filled(player.hover.as_ref()))
            .unwrap_or(if foe_hidden { "En attente" } else { "—" })
    };
    Member {
        team: player.team.to_string(),
        cell_id: player.cell_id,
        champion_id: player.champion_id,
        name: name.to_owned(),
        img: if foe_hidden {
            None
        } else {
            champions.image(i64::from(shown))
        },
        role: role_label(player.role).unwrap_or("—").to_owned(),
        status: status(player, kind),
        order: player.pick_order,
        swap,
        acting: player.is_acting,
        pending: foe_hidden || shown == 0,
        hovering: hover_id != 0 && player.champion_id == 0,
        left,
        top,
        delay,
    }
}

/// L'emplacement adverse que le LCU ne liste pas encore.
fn unknown_foe() -> SnapshotPlayer {
    SnapshotPlayer {
        team: "enemy".into(),
        cell_id: None,
        champion_id: 0,
        champion: None,
        hover_id: 0,
        hover: None,
        skin_id: 0,
        role: None,
        role_source: None,
        role_confidence: None,
        is_local: false,
        is_acting: false,
        pick_order: None,
    }
}

/// Les deux sceaux : moi à la pointe haute, mes alliés puis les adversaires sur les branches.
fn seals(snapshot: &DraftSnapshot, champions: &Champions, intro: bool) -> Seals {
    let kind = snapshot.kind.as_deref();
    let me_index = snapshot.allies.iter().position(|player| player.is_local);
    let mut buttons = swap_buttons(snapshot);
    let mut others: Vec<&SnapshotPlayer> = snapshot
        .allies
        .iter()
        .enumerate()
        .filter(|(index, _)| Some(*index) != me_index)
        .map(|(_, player)| player)
        .collect();
    others.sort_by_key(|player| role_rank(player.role));
    let ally_members = others
        .iter()
        .zip(DRAFT_ALLY_BRANCHES)
        .enumerate()
        .map(|(i, (player, branch))| {
            let delay = if intro {
                1200 + 90 * u32::try_from(i).unwrap_or_default()
            } else {
                0
            };
            let swap = buttons.remove(&player.cell_id).unwrap_or_default();
            member(player, branch, champions, kind, delay, swap)
        })
        .collect();

    let mut free: Vec<usize> = (0..DRAFT_STAR.len()).collect();
    let mut placed: Vec<(usize, &SnapshotPlayer)> = Vec::new();
    let mut unplaced: Vec<&SnapshotPlayer> = Vec::new();
    for player in &snapshot.enemies {
        let branch = (player.champion_id != 0 && kind != Some("ban"))
            .then(|| role_rank(player.role))
            .filter(|branch| free.contains(branch));
        if let Some(branch) = branch {
            free.retain(|known| *known != branch);
            placed.push((branch, player));
        } else {
            unplaced.push(player);
        }
    }
    let spots = free.len();
    for player in unplaced.into_iter().take(spots) {
        placed.push((free.remove(0), player));
    }
    placed.sort_by_key(|(branch, _)| *branch);
    let mut foes: Vec<Member> = placed
        .iter()
        .enumerate()
        .map(|(i, (branch, player))| {
            let delay = if intro {
                1250 + 90 * u32::try_from(i).unwrap_or_default()
            } else {
                0
            };
            member(player, *branch, champions, kind, delay, Vec::new())
        })
        .collect();
    let unknown = unknown_foe();
    foes.extend(
        free.iter()
            .map(|branch| member(&unknown, *branch, champions, kind, 0, Vec::new())),
    );

    let me = me_index.map(|index| {
        let me = &snapshot.allies[index];
        let shown = if me.champion_id == 0 {
            me.hover_id
        } else {
            me.champion_id
        };
        let locked = me.champion_id != 0;
        Me {
            cell_id: me.cell_id,
            order: me.pick_order,
            acting: me.is_acting,
            champion_id: me.champion_id,
            name: filled(me.champion.as_ref())
                .or_else(|| filled(me.hover.as_ref()))
                .unwrap_or("Choisir")
                .to_owned(),
            img: champions.image(i64::from(shown)),
            role: role_label(me.role.or(snapshot.local_role))
                .unwrap_or("—")
                .to_owned(),
            locked,
            state: if locked {
                "verrouillé"
            } else if me.hover_id != 0 {
                "survol"
            } else {
                "intention"
            }
            .to_owned(),
            opacity: if locked { 1.0 } else { 0.6 },
        }
    });
    Seals {
        allies: ally_members,
        foes,
        me,
    }
}

fn ban_slot(ban: Option<&SnapshotBan>, champions: &Champions, state: &str) -> BanSlot {
    BanSlot {
        champion_id: ban.map(|ban| ban.champion_id),
        name: ban.map(|ban| ban.champion.clone()),
        img: ban.and_then(|ban| champions.image(i64::from(ban.champion_id))),
        state: state.to_owned(),
    }
}

/// Les bans de l'en-tête : le mien, ceux de mon camp, ceux des adversaires (cachés en phase de bans).
fn ban_strips(snapshot: &DraftSnapshot, champions: &Champions) -> Strips {
    let in_ban_phase = snapshot.kind.as_deref() == Some("ban");
    let me = match (&snapshot.my_ban, &snapshot.my_ban_hover) {
        (Some(mine), _) => ban_slot(Some(mine), champions, "done"),
        (None, Some(hover)) => ban_slot(Some(hover), champions, "aim"),
        (None, None) => ban_slot(None, champions, "open"),
    };
    let mine_id = snapshot.my_ban.as_ref().map(|ban| ban.champion_id);
    let mut allies: Vec<BanSlot> = snapshot
        .ally_bans
        .iter()
        .filter(|ban| Some(ban.champion_id) != mine_id)
        .map(|ban| ban_slot(Some(ban), champions, "done"))
        .collect();
    while allies.len() < 4 {
        allies.push(ban_slot(None, champions, "hidden"));
    }
    allies.truncate(4);
    let foes = if in_ban_phase && snapshot.enemy_bans.is_empty() {
        (0..5)
            .map(|_| ban_slot(None, champions, "hidden"))
            .collect()
    } else {
        snapshot
            .enemy_bans
            .iter()
            .map(|ban| ban_slot(Some(ban), champions, "done"))
            .collect()
    };
    Strips { me, allies, foes }
}

/// La victoire immédiate (0 à 1) de chaque champion de la table, quand le Live Coach l'a calculée.
fn immediate(snapshot: &DraftSnapshot) -> BTreeMap<u32, f64> {
    snapshot
        .champions
        .iter()
        .filter_map(|row| Some((row.champion_id, row.win_probability?)))
        .collect()
}

/// La sous-ligne « dont toi sur X » : ma maîtrise du champion, ou l'absence de partie (SPEC-41 §4.4).
fn personal(rec: &SnapshotRecommendation) -> String {
    if rec.personal_games == 0 {
        return format!("aucune partie sur {}", rec.champion);
    }
    match rec.personal_points {
        Some(points) if points != 0.0 => {
            let count = plural_games(rec.personal_games);
            format!(
                "dont toi sur {} : {} pts ({count})",
                rec.champion,
                signed(points, 1)
            )
        }
        _ => String::new(),
    }
}

fn plural_games(games: usize) -> String {
    format!("{games} partie{}", if games == 1 { "" } else { "s" })
}

/// « Force +0,4 · duel +4,2 » : ce qui explique l'ordre quand il diverge du % (SPEC-46 §4.5).
fn decomposition(rec: &SnapshotRecommendation) -> String {
    let text = DRAFT_PART_LABELS
        .iter()
        .filter_map(|(key, label)| Some(format!("{label} {}", signed(*rec.parts.get(*key)?, 1))))
        .collect::<Vec<_>>()
        .join(" · ");
    let mut chars = text.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// « Connu +1,20 · Exposition −0,85 » : la règle D en points (SPEC-55 §4.5).
fn exposure_line(rec: &SnapshotRecommendation) -> String {
    [
        rec.known_points
            .map(|points| format!("Connu {}", signed(points, 2))),
        rec.exposure_points
            .map(|points| format!("Exposition {}", signed(points, 2))),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ")
}

/// « Darius (Top) » : la réponse attendue du vis-à-vis, vide sans anticipation (SPEC-48).
#[must_use]
pub fn reply_name(rec: &SnapshotRecommendation) -> String {
    let Some(reply) = &rec.reply else {
        return String::new();
    };
    match reply.lane {
        Some(lane) => format!(
            "{} ({})",
            reply.champion,
            role_label(Some(lane)).unwrap_or(lane.as_str())
        ),
        None => reply.champion.clone(),
    }
}

/// Les segments non vides, séparés par « · ».
fn joined(parts: &[&str]) -> String {
    parts
        .iter()
        .filter(|part| !part.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Les cartes de pick : victoire immédiate, écart à la base, réponse attendue du vis-à-vis.
fn recommendations(snapshot: &DraftSnapshot, champions: &Champions) -> Vec<RecCard> {
    let now_of = immediate(snapshot);
    let base = snapshot.base_probability;
    snapshot
        .recommendations
        .iter()
        .take(DRAFT_REC_COUNT)
        .enumerate()
        .map(|(index, rec)| {
            let now = rec.champion_id.and_then(|id| now_of.get(&id).copied());
            let (win, delta) = match now {
                None => (rec.win_probability, rec.delta),
                Some(now) => (now, base.map(|base| (now - base) * 100.0)),
            };
            let reply = reply_name(rec);
            let line = if reply.is_empty() {
                String::new()
            } else {
                format!(
                    "Réponse attendue : {reply}, {} %",
                    fr(rec.win_probability * 100.0, 2)
                )
            };
            let head = if snapshot.exposure {
                let head = exposure_line(rec);
                // Counterpick : la carte n° 1 dit le duel compté contre le vis-à-vis.
                match (index, &snapshot.versus, rec.parts.get("duel")) {
                    (0, Some(versus), Some(duel)) if !versus.is_empty() => {
                        let duel = format!("Duel vs {versus} {}", signed(*duel, 2));
                        joined(&[&duel, &head])
                    }
                    _ => head,
                }
            } else {
                decomposition(rec)
            };
            RecCard {
                champion_id: rec.champion_id,
                name: rec.champion.clone(),
                img: rec
                    .champion_id
                    .and_then(|id| champions.image(i64::from(id))),
                hue: DRAFT_REC_HUES[index % DRAFT_REC_HUES.len()].to_owned(),
                games: format!("{} games", games_short(rec.games)),
                win: format!("{} %", fr(win * 100.0, 2)),
                delta: delta.map(|delta| format!("{} pts", signed(delta, 1))),
                up: delta.is_none_or(|delta| delta >= 0.0),
                line: joined(&[&head, &line, &personal(rec)]),
                delay: 500 + 90 * u32::try_from(index).unwrap_or(0),
            }
        })
        .collect()
}

/// Les bans conseillés : gain en points et justification.
fn ban_cards(snapshot: &DraftSnapshot, champions: &Champions) -> Vec<BanCard> {
    snapshot
        .ban_advice
        .iter()
        .enumerate()
        .map(|(index, advice)| BanCard {
            champion_id: advice.champion_id,
            name: advice.champion.clone(),
            img: advice
                .champion_id
                .and_then(|id| champions.image(i64::from(id))),
            hue: DRAFT_BAN_HUES[index % DRAFT_BAN_HUES.len()].to_owned(),
            gain: format!("+{}", fr(advice.gain, 1)),
            line: format!(
                "Ta meilleure réponse : {} ({} pts)",
                advice.best_response,
                signed(advice.best_response_value, 1)
            ),
            delay: 500 + 90 * u32::try_from(index).unwrap_or(0),
        })
        .collect()
}

fn phase(snapshot: &DraftSnapshot, me: Option<&Me>) -> &'static str {
    if snapshot.kind.as_deref() == Some("ban") {
        "ban"
    } else if me.is_some_and(|me| me.locked) {
        if snapshot.phase == "FINALIZATION" {
            "final"
        } else {
            "locked"
        }
    } else if snapshot.my_turn {
        "pick_turn"
    } else {
        "pick_wait"
    }
}

/// La sélection de skin du champion verrouillé : cartes, skin choisi, possession.
#[must_use]
pub fn skin_row(
    snapshot: &DraftSnapshot,
    champions: &Champions,
    skins: Option<&[Skin]>,
) -> SkinRow {
    let me = snapshot.allies.iter().find(|player| player.is_local);
    let champion_id = me.map_or(0, |me| me.champion_id);
    let ddragon = champions.ddragon_id(i64::from(champion_id));
    let chosen = match me.map_or(0, |me| me.skin_id) {
        0 => i64::from(champion_id) * 1000,
        id => i64::from(id),
    };
    let cards: Vec<SkinCard> = skins
        .unwrap_or_default()
        .iter()
        .map(|skin| SkinCard {
            id: skin.id,
            num: skin.num,
            name: if skin.num == 0 || skin.base {
                "Classique".to_owned()
            } else {
                skin.name.clone()
            },
            owned: skin.owned,
            img: ddragon.map(|ddragon| format!("/assets/loading/{ddragon}_{}.jpg", skin.num)),
        })
        .collect();
    let current = cards
        .iter()
        .find(|card| card.id == chosen)
        .or_else(|| cards.first());
    SkinRow {
        available: skins.is_some(),
        chosen_id: chosen,
        chosen_name: current.map_or("Classique".to_owned(), |card| card.name.clone()),
        owned: cards.iter().filter(|card| card.owned).count(),
        splash: ddragon
            .zip(current)
            .map(|(ddragon, card)| format!("/assets/splash/{ddragon}_{}.jpg", card.num)),
        cards,
    }
}

/// Tout ce que l'écran de draft dessine ; vide hors champ select. `skins` : ceux que le client liste
/// pour mon champion, lus seulement une fois verrouillé.
#[must_use]
#[allow(
    clippy::too_many_lines,
    reason = "le miroir de `stage_view` du Python, un bloc par clé de la vue"
)]
pub fn stage_view(
    snapshot: Option<&DraftSnapshot>,
    champions: &Champions,
    intro: bool,
    skins: Option<&[Skin]>,
) -> StageView {
    let Some(snapshot) = snapshot else {
        return StageView::Empty(Empty::VIEW);
    };
    let sealed = seals(snapshot, champions, intro);
    let phase = phase(snapshot, sealed.me.as_ref());
    let recs = recommendations(snapshot, champions);
    let bans = ban_cards(snapshot, champions);
    let skin = skin_row(
        snapshot,
        champions,
        skins.filter(|_| matches!(phase, "locked" | "final")),
    );
    let (base, projected) = (snapshot.base_probability, snapshot.projected_probability);
    let now_of = immediate(snapshot);
    // La jauge lit l'immédiat de tout champion libre, repli sur le classement.
    let mut win: BTreeMap<String, f64> = snapshot
        .recommendations
        .iter()
        .filter_map(|rec| Some((rec.champion_id.filter(|id| *id != 0)?, rec.win_probability)))
        .map(|(id, probability)| (id.to_string(), probability))
        .collect();
    win.extend(now_of.iter().map(|(id, p)| (id.to_string(), *p)));
    let mut names: BTreeMap<String, String> = win
        .keys()
        .map(|id| {
            let name = id
                .parse()
                .map_or_else(|_| id.clone(), |id| champions.name(id));
            (id.clone(), name)
        })
        .collect();
    let known = recs
        .iter()
        .map(|card| (card.champion_id, &card.name))
        .chain(bans.iter().map(|card| (card.champion_id, &card.name)));
    for (id, name) in known {
        if let Some(id) = id.filter(|id| *id != 0) {
            names.insert(id.to_string(), name.clone());
        }
    }
    let me = sealed.me.as_ref();
    let local = snapshot.allies.iter().find(|player| player.is_local);
    let locked_id = me.map_or(0, |me| me.champion_id);
    let hover_id = match locked_id {
        0 => local.map_or(0, |me| me.hover_id),
        id => id,
    };
    let state = StageState {
        phase: phase.to_owned(),
        kind: snapshot.kind.as_deref().map(str::to_owned),
        my_turn: snapshot.my_turn,
        time_left_ms: snapshot.time_left_ms,
        time_total_ms: snapshot.time_total_ms,
        base,
        projected,
        shown: projected.or(base),
        win,
        hover_id,
        locked_id,
        skin_id: skin.chosen_id,
        loadout: signature(&serde_json::json!([
            snapshot.loadout,
            snapshot.versus,
            snapshot.local_role.map(Role::as_str)
        ])),
        my_ban_id: snapshot.my_ban.as_ref().map_or(0, |ban| ban.champion_id),
        ban_hover_id: snapshot
            .my_ban_hover
            .as_ref()
            .map_or(0, |ban| ban.champion_id),
        recs: recs.iter().map(|card| card.champion_id).collect(),
        bans: bans.iter().map(|card| card.champion_id).collect(),
        names,
    };
    let role = role_label(snapshot.local_role).unwrap_or("");
    let versus = snapshot
        .versus
        .as_deref()
        .filter(|versus| !versus.is_empty());
    let mut parts: Vec<String> = filled(snapshot.pool_name.as_ref())
        .map(|pool| format!("Pool {pool}"))
        .into_iter()
        .collect();
    if !snapshot.skipped.is_empty() {
        let where_ = if role.is_empty() {
            String::new()
        } else {
            format!(" en {role}")
        };
        let listed = snapshot
            .skipped
            .iter()
            .map(|skipped| {
                format!(
                    "{} ({} games)",
                    skipped.champion,
                    games_count(skipped.games)
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        parts.push(format!("sans données exploitables{where_} : {listed}"));
    }
    StageView::Full(Box::new(Stage {
        empty: false,
        intro,
        rec_title: format!(
            "Recommandations{}{}",
            if role.is_empty() {
                String::new()
            } else {
                format!(" · {role}")
            },
            versus.map_or(String::new(), |versus| format!(" contre {versus}")),
        ),
        rec_sub: parts.join(" · "),
        rec_empty:
            "Aucune recommandation pour le moment : un pick adverse ou le grimoire en donnera."
                .to_owned(),
        phase: phase.to_owned(),
        title: lookup(&DRAFT_PHASE_TITLES, phase)
            .unwrap_or_default()
            .to_owned(),
        advice: lookup(&DRAFT_PHASE_ADVICE, phase)
            .unwrap_or_default()
            .to_owned(),
        role: role.to_owned(),
        swap_requests: swap_requests(snapshot),
        pick_advice: pick_advice_view(snapshot),
        strips: ban_strips(snapshot, champions),
        seals: sealed,
        skin,
        recs,
        ban_cards: bans,
        skipped: snapshot
            .skipped
            .iter()
            .map(|skipped| Skipped {
                champion: skipped.champion.clone(),
                games: skipped.games,
                reason: skipped.reason.to_string(),
                champion_id: skipped.champion_id,
            })
            .collect(),
        pool_name: snapshot.pool_name.clone(),
        strategies: snapshot
            .strategies
            .iter()
            .map(|name| StrategyChoice {
                name: name.clone(),
                active: snapshot.strategy.as_ref() == Some(name),
            })
            .collect(),
        balance: Balance { base, projected },
        state,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_milliers_et_les_parties_s_ecrivent_comme_le_python() {
        assert_eq!(games_count(91_696), "91 696");
        assert_eq!(games_count(999), "999");
        assert_eq!(games_count(1_000_000), "1 000 000");
        assert_eq!(games_short(None), "—");
        assert_eq!(games_short(Some(999)), "999");
        assert_eq!(games_short(Some(651_900)), "651,9k");
    }

    #[test]
    fn les_branches_du_pentacle_tombent_sur_une_decimale() {
        assert_eq!(branch_point(1), (394.7, 155.3));
        assert_eq!(branch_point(0), (214.0, 24.0));
    }

    #[test]
    fn la_confiance_s_arrondit_au_pair_comme_round_du_python() {
        assert_eq!((62.5_f64).round_ties_even().to_bits(), 62.0_f64.to_bits());
    }
}
