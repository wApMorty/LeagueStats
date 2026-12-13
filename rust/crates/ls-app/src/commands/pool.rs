//! Écran Pool : ouvrir un pool, l'éditer et charger son arbre (`/pool`, `/pool/{action}` et
//! `/pool/arbre` du client Python, mêmes refus, mêmes messages).
//!
//! Un refus de l'édition s'affiche dans le corps de l'écran (le `notice` de la vue, comme le 200 du
//! Python), jamais en erreur. Chaque édition écrit en une seule transaction ; elle efface les bans en
//! cache du pool (la draft les recalcule à la volée), sauf `actif` et `role` qui ne touchent qu'aux
//! réglages. Le Live Coach recharge le pool par défaut s'il a été édité, jamais pour `role`.
//!
//! Les pools système ne sont pas en base : on peut les ouvrir et les dupliquer, mais pas les rendre
//! actifs ni les désigner à un poste (écart assumé avec le Python, `active_pool_id` et `role_pools`
//! pointent `pools`).

use ls_db::repo::pool_bans::clear_pool_bans;
use ls_db::repo::pools::{
    PoolChampionRow, append_pool_champion, create_pool, delete_pool, insert_pool_champions,
    remove_pool_champion, set_role_pool,
};
use ls_db::repo::settings::set_active_pool;
use ls_db::{Db, DbError};
use ls_domain::config::client::POOL_ROLE_LABELS;
use ls_domain::view::{PoolTreeView, PoolView, Refusal};
use ls_domain::{ChampionId, Role};
use ls_draft::pool::{Pool, Pools, load_pools};
use ls_live::Command;
use tauri::State;

use crate::state::AppState;
use crate::views::Champions;
use crate::views::pool::{
    Names, by_id, find, label as member_label, pool_view as build, read_names, tree_view,
};

/// Le refus d'une action sur un pool système.
const SYSTEM_HINT: &str = "Pool système : duplique-le pour le modifier";
/// Le refus d'un nom vide ou déjà pris.
const NAME_TAKEN: &str = "Nom de pool vide ou déjà pris";

/// Ce que l'édition écrit en base.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Write {
    /// Rien à écrire (un champion déjà présent ou absent).
    Nothing,
    /// Un pool vide.
    Create { name: String },
    /// Une copie : rôle, champions et description du pool d'origine.
    Duplicate {
        name: String,
        role: Option<Role>,
        description: String,
        champions: Vec<ChampionId>,
    },
    /// Le pool par défaut.
    Active(i64),
    /// Le pool d'un poste ; `None` : plus de pool désigné.
    Lane { lane: Role, pool: Option<i64> },
    /// Supprime le pool.
    Delete(i64),
    /// Ajoute un champion en dernier.
    Add { pool: i64, champion: ChampionId },
    /// Retire un champion.
    Remove { pool: i64, champion: ChampionId },
}

/// Ce que décide une action : l'écriture, la note affichée, le pool à ouvrir ensuite (`None` après une
/// suppression).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Decision {
    write: Write,
    notice: String,
    selected: Option<String>,
}

/// Ajouter un champion au pool ou l'en retirer : l'écriture et la note, ou le refus d'un nom inconnu.
fn membership(
    pool: &Pool,
    names: &Names,
    id: i64,
    adding: bool,
    arg: &str,
) -> Result<(Write, String), Refusal> {
    let labels = by_id(names);
    let mut known: Vec<(String, ChampionId, String)> = names
        .iter()
        .map(|(champion, label)| (label.to_lowercase(), *champion, label.clone()))
        .collect();
    known.extend(pool.champions.iter().map(|&champion| {
        let name = member_label(&labels, champion);
        (name.to_lowercase(), champion, name)
    }));
    let wanted = arg.to_lowercase();
    // Le dernier venu l'emporte, comme le `|` des deux dictionnaires du Python.
    let Some((_, champion, label)) = known.iter().rev().find(|(key, _, _)| *key == wanted) else {
        return Err(Refusal::new(format!("Champion inconnu : « {arg} »")));
    };
    let champion = *champion;
    let write = match (adding, pool.champions.contains(&champion)) {
        (true, false) => Write::Add { pool: id, champion },
        (false, true) => Write::Remove { pool: id, champion },
        _ => Write::Nothing,
    };
    let notice = if write == Write::Nothing {
        format!("{label} : rien à changer")
    } else {
        let verb = if adding { "ajouté à" } else { "retiré de" };
        format!("{label} {verb} « {} »", pool.name)
    };
    Ok((write, notice))
}

/// Une lecture ou une écriture que la base a refusée : détaillée au journal, résumée à l'écran.
fn failed(what: &str, error: &impl std::fmt::Display) -> Refusal {
    tracing::warn!("[ALERTE] {what} : {error}");
    Refusal::new(format!("{what} : {error}"))
}

/// Applique `action` en mémoire (`edit` de `pools.py`).
///
/// # Errors
///
/// [`Refusal`] : action inconnue, pool inconnu ou système, nom vide ou déjà pris, champion inconnu.
fn decide(
    pools: &Pools,
    names: &Names,
    action: &str,
    name: &str,
    arg: &str,
) -> Result<Decision, Refusal> {
    let arg = arg.trim();
    let taken = |wanted: &str| wanted.is_empty() || find(pools, wanted).is_some();
    let done = |write, notice: String, selected: Option<&str>| {
        Ok(Decision {
            write,
            notice,
            selected: selected.map(str::to_owned),
        })
    };
    if action == "creer" {
        if taken(arg) {
            return Err(Refusal::new(NAME_TAKEN));
        }
        let write = Write::Create {
            name: arg.to_owned(),
        };
        return done(write, format!("Pool « {arg} » créé"), Some(arg));
    }
    let pool = find(pools, name).ok_or_else(|| Refusal::new("Pool inconnu"))?;
    // Un pool système n'est pas en base : sans identifiant, rien à désigner ni à modifier.
    let stored = pool.id.ok_or_else(|| Refusal::new(SYSTEM_HINT));
    match action {
        "actif" => done(
            Write::Active(stored?),
            format!("Pool actif : « {name} » (appliqué dès la prochaine draft)"),
            Some(name),
        ),
        "role" => {
            let (lane, label) = POOL_ROLE_LABELS
                .iter()
                .find(|(lane, _)| *lane == arg)
                .and_then(|&(lane, label)| Some((lane.parse::<Role>().ok()?, label)))
                .ok_or_else(|| Refusal::new("Poste inconnu"))?;
            let id = stored?;
            let already = pools
                .designated(lane)
                .is_some_and(|designated| designated.name == name);
            let write = Write::Lane {
                lane,
                pool: (!already).then_some(id),
            };
            let notice = if already {
                format!("Poste {label} : plus de pool désigné")
            } else {
                format!("Pool « {name} » pour le poste {label} (appliqué dès la prochaine draft)")
            };
            done(write, notice, Some(name))
        }
        "dupliquer" => {
            if taken(arg) {
                return Err(Refusal::new(NAME_TAKEN));
            }
            let description = if pool.description.is_empty() {
                format!("Copy of {name}")
            } else {
                format!("Copy of {}", pool.description)
            };
            let write = Write::Duplicate {
                name: arg.to_owned(),
                role: pool.role,
                description,
                champions: pool.champions.clone(),
            };
            done(
                write,
                format!("« {name} » dupliqué en « {arg} »"),
                Some(arg),
            )
        }
        _ if pool.system => Err(Refusal::new(SYSTEM_HINT)),
        "supprimer" => done(
            Write::Delete(stored?),
            format!("Pool « {name} » supprimé"),
            None,
        ),
        "ajouter" | "retirer" => {
            membership(pool, names, stored?, action == "ajouter", arg).map(|(write, notice)| {
                Decision {
                    write,
                    notice,
                    selected: Some(name.to_owned()),
                }
            })
        }
        _ => Err(Refusal::new("Action inconnue")),
    }
}

/// Écrit la décision et efface les bans en cache de `forget`, en une seule transaction : un échec au
/// milieu n'écrit rien.
async fn commit(db: &Db, write: &Write, forget: Option<i64>) -> Result<(), DbError> {
    let mut tx = db.begin().await?;
    match write {
        Write::Nothing => {}
        Write::Create { name } => {
            create_pool(&mut tx, name, None, None).await?;
        }
        Write::Duplicate {
            name,
            role,
            description,
            champions,
        } => {
            let id = create_pool(&mut tx, name, role.map(Role::as_str), Some(description)).await?;
            let rows: Vec<PoolChampionRow> = champions
                .iter()
                .zip(0_i64..)
                .map(|(champion, position)| PoolChampionRow {
                    pool_id: id,
                    position,
                    champion_id: i64::from(champion.0),
                })
                .collect();
            insert_pool_champions(&mut tx, &rows).await?;
        }
        Write::Active(id) => set_active_pool(&mut tx, Some(*id)).await?,
        Write::Lane { lane, pool } => set_role_pool(&mut tx, lane.as_str(), *pool).await?,
        Write::Delete(id) => delete_pool(&mut tx, *id).await?,
        Write::Add { pool, champion } => {
            append_pool_champion(&mut tx, *pool, i64::from(champion.0)).await?;
        }
        Write::Remove { pool, champion } => {
            remove_pool_champion(&mut tx, *pool, i64::from(champion.0)).await?;
        }
    }
    if let Some(pool) = forget {
        clear_pool_bans(&mut tx, pool).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Le résultat d'une édition : l'écran à jour, et si le Live Coach doit recharger son pool.
#[derive(Debug)]
pub struct Edited {
    /// L'écran, avec la note de l'édition ou son refus.
    pub view: PoolView,
    /// Le Live Coach recharge son pool à la prochaine draft.
    pub reload: bool,
}

/// Édite un pool et rend l'écran, avec la note de l'édition ou son refus.
///
/// # Errors
///
/// [`Refusal`] si la base est illisible : un refus de l'édition est dans le `notice` de la vue.
pub async fn edit(db: &Db, action: &str, name: &str, arg: &str) -> Result<Edited, Refusal> {
    let names = read_names(db)
        .await
        .map_err(|error| failed("Champions non lus", &error))?;
    let before = load_pools(db)
        .await
        .map_err(|error| failed("Pools non lus", &error))?;
    let prefs_only = matches!(action, "actif" | "role");
    let saved = match decide(&before, &names, action, name, arg) {
        Err(refusal) => Err(refusal.message),
        Ok(Decision {
            write,
            notice,
            selected,
        }) => {
            let forget = find(&before, name)
                .and_then(|pool| pool.id)
                .filter(|_| !prefs_only && !matches!(write, Write::Delete(_)));
            match commit(db, &write, forget).await {
                Ok(()) => Ok((notice, selected)),
                Err(error) => {
                    tracing::warn!("[ALERTE] Pool non écrit : {error}");
                    let message = if prefs_only {
                        "Préférences non enregistrées"
                    } else {
                        "Pools non enregistrés"
                    };
                    Err(message.to_owned())
                }
            }
        }
    };
    let (notice, selected, pools, wrote) = match saved {
        Ok((notice, selected)) => {
            let after = load_pools(db)
                .await
                .map_err(|error| failed("Pools non lus", &error))?;
            (notice, selected, after, true)
        }
        Err(notice) => (notice, Some(name.to_owned()), before, false),
    };
    // Le Live Coach recharge le pool par défaut à la prochaine draft ; rien n'est déposé pour un poste.
    let reload = wrote
        && action != "role"
        && pools
            .default_pool()
            .is_some_and(|default| default.name == name);
    Ok(Edited {
        view: build(&pools, &names, selected.as_deref(), Some(notice)),
        reload,
    })
}

/// Le pool `nom` (à défaut le pool par défaut) avec ses champions, et la liste des pools.
#[tauri::command]
pub(crate) async fn pool_view(
    state: State<'_, AppState>,
    nom: Option<String>,
) -> Result<PoolView, Refusal> {
    let db = &state.shared.db;
    let names = read_names(db)
        .await
        .map_err(|error| failed("Champions non lus", &error))?;
    let pools = load_pools(db)
        .await
        .map_err(|error| failed("Pools non lus", &error))?;
    Ok(build(&pools, &names, nom.as_deref(), None))
}

/// Choisit le pool par défaut (`actif`), désigne un pool pour un poste (`role`, `arg` = le poste), crée,
/// duplique, supprime un pool ou y ajoute et retire un champion (`ajouter`, `retirer`).
#[tauri::command]
pub(crate) async fn pool_edit(
    state: State<'_, AppState>,
    action: String,
    name: String,
    arg: String,
) -> Result<PoolView, Refusal> {
    let edited = edit(&state.shared.db, &action, &name, &arg).await?;
    if edited.reload {
        state.shared.command(Command::Reload);
    }
    Ok(edited.view)
}

/// L'arbre de décision du pool `nom`, chargé après l'écran.
#[tauri::command]
pub(crate) async fn pool_tree(
    state: State<'_, AppState>,
    nom: String,
) -> Result<PoolTreeView, Refusal> {
    let db = &state.shared.db;
    let pools = load_pools(db)
        .await
        .map_err(|error| failed("Pools non lus", &error))?;
    let pool: &Pool = find(&pools, &nom).ok_or_else(|| Refusal::new("Pool inconnu"))?;
    let champions = Champions::load(db, &state.assets).await;
    Ok(tree_view(db, &pools, pool, champions).await)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use ls_db::repo::pool_bans::{PoolBanRow, list_pool_bans, replace_pool_bans};
    use ls_db::repo::reference::{ChampionRow, MatchupRow, insert_champions, insert_matchups};
    use ls_db::repo::settings::list_settings;
    use ls_draft::bans::{BanRequest, load_cached, recommendations};
    use ls_model::game_eval::GameEvaluator;
    use ls_model::matrix::MatchupMatrix;

    use super::*;

    /// Ahri(1), Annie(2), Zed(3), Lux(6) au mid, Garen(4) et Jax(5) au top : les pools système « All Mid
    /// Champions » et « All Top Champions ».
    async fn base() -> Db {
        let db = Db::open_in_memory().await.unwrap();
        let champion = |id, name: &str| ChampionRow {
            id,
            slug: name.to_owned(),
            name: name.to_owned(),
            title: None,
        };
        let matchup = |champion_id, enemy_id, role: &str, delta2| MatchupRow {
            champion_id,
            enemy_id,
            role: role.to_owned(),
            winrate: 50.0 + delta2,
            delta1: delta2,
            delta2,
            pickrate: 5.0,
            games: 5000,
        };
        let mut rows = Vec::new();
        for (champion_id, enemy_id, delta2) in [
            (1, 3, 2.0),
            (3, 1, -2.0),
            (1, 6, 1.0),
            (6, 1, -1.0),
            (2, 3, -3.0),
            (3, 2, 3.0),
            (2, 6, 0.5),
            (6, 2, -0.5),
            (3, 6, 1.5),
            (6, 3, -1.5),
            (1, 2, 0.8),
            (2, 1, -0.8),
        ] {
            rows.push(matchup(champion_id, enemy_id, "middle", delta2));
        }
        rows.push(matchup(4, 5, "top", 1.0));
        rows.push(matchup(5, 4, "top", -1.0));
        let mut tx = db.begin().await.unwrap();
        insert_champions(
            &mut tx,
            &[
                champion(1, "Ahri"),
                champion(2, "Annie"),
                champion(3, "Zed"),
                champion(4, "Garen"),
                champion(5, "Jax"),
                champion(6, "Lux"),
            ],
        )
        .await
        .unwrap();
        insert_matchups(&mut tx, &rows).await.unwrap();
        tx.commit().await.unwrap();
        db
    }

    /// Une édition : la note de la vue et si le Live Coach doit recharger.
    async fn run(db: &Db, action: &str, name: &str, arg: &str) -> (String, bool) {
        let edited = edit(db, action, name, arg).await.unwrap();
        (edited.view.notice.unwrap(), edited.reload)
    }

    async fn pools(db: &Db) -> Pools {
        load_pools(db).await.unwrap()
    }

    fn members(pools: &Pools, name: &str) -> Vec<u32> {
        find(pools, name)
            .unwrap()
            .champions
            .iter()
            .map(|c| c.0)
            .collect()
    }

    #[tokio::test]
    async fn chaque_action_ecrit_en_base_et_le_dit() {
        let db = base().await;
        let (notice, _) = run(&db, "creer", "", "  Mes mids ").await;
        assert_eq!(notice, "Pool « Mes mids » créé");
        // Le nom du champion se lit sans casse ; le pool le garde dans l'ordre d'ajout.
        for (arg, expected) in [
            ("zed", "Zed ajouté à « Mes mids »"),
            ("AHRI", "Ahri ajouté à « Mes mids »"),
            ("ahri", "Ahri : rien à changer"),
        ] {
            assert_eq!(run(&db, "ajouter", "Mes mids", arg).await.0, expected);
        }
        assert_eq!(members(&pools(&db).await, "Mes mids"), [3, 1]);
        assert_eq!(
            run(&db, "retirer", "Mes mids", "zed").await.0,
            "Zed retiré de « Mes mids »"
        );
        assert_eq!(
            run(&db, "retirer", "Mes mids", "zed").await.0,
            "Zed : rien à changer"
        );
        assert_eq!(members(&pools(&db).await, "Mes mids"), [1]);

        let (notice, _) = run(&db, "actif", "Mes mids", "").await;
        assert_eq!(
            notice,
            "Pool actif : « Mes mids » (appliqué dès la prochaine draft)"
        );
        assert_eq!(
            run(&db, "role", "Mes mids", "middle").await.0,
            "Pool « Mes mids » pour le poste Mid (appliqué dès la prochaine draft)"
        );
        let after = pools(&db).await;
        assert_eq!(after.default_pool().unwrap().name, "Mes mids");
        assert_eq!(
            after.designated(Role::Middle).unwrap().name,
            "Mes mids",
            "le poste désigne le pool"
        );
        assert_eq!(
            run(&db, "role", "Mes mids", "middle").await.0,
            "Poste Mid : plus de pool désigné"
        );
        assert!(pools(&db).await.designated(Role::Middle).is_none());

        // Une copie d'un pool système garde ses champions et son rôle, et se décrit comme le Python.
        let (notice, _) = run(&db, "dupliquer", "All Mid Champions", "Copie").await;
        assert_eq!(notice, "« All Mid Champions » dupliqué en « Copie »");
        let after = pools(&db).await;
        let copy = find(&after, "Copie").unwrap();
        assert_eq!(copy.role, Some(Role::Middle));
        assert_eq!(
            copy.description,
            "Copy of Complete list of viable mid lane champions"
        );
        assert_eq!(
            members(&after, "Copie"),
            [1, 2, 6, 3],
            "les champions par nom"
        );
        run(&db, "dupliquer", "Mes mids", "Autre").await;
        let after = pools(&db).await;
        assert_eq!(
            find(&after, "Autre").unwrap().description,
            "Copy of Mes mids"
        );

        assert_eq!(
            run(&db, "supprimer", "Copie", "").await.0,
            "Pool « Copie » supprimé"
        );
        assert!(find(&pools(&db).await, "Copie").is_none());
        // Supprimer le pool par défaut efface le réglage.
        run(&db, "supprimer", "Mes mids", "").await;
        assert!(pools(&db).await.default_pool().is_none());
    }

    #[tokio::test]
    async fn chaque_refus_est_rendu_dans_l_ecran_sans_rien_ecrire() {
        let db = base().await;
        run(&db, "creer", "", "Mes mids").await;
        run(&db, "ajouter", "Mes mids", "Ahri").await;
        let before = pools(&db).await;
        for (action, name, arg, message) in [
            ("creer", "", "", NAME_TAKEN),
            ("creer", "", "Mes mids", NAME_TAKEN),
            ("creer", "", "All Mid Champions", NAME_TAKEN),
            ("dupliquer", "Mes mids", "  ", NAME_TAKEN),
            ("dupliquer", "Mes mids", "Mes mids", NAME_TAKEN),
            ("dupliquer", "Absent", "Copie", "Pool inconnu"),
            ("actif", "Absent", "", "Pool inconnu"),
            ("actif", "All Mid Champions", "", SYSTEM_HINT),
            ("role", "Mes mids", "mid", "Poste inconnu"),
            ("role", "Mes mids", "", "Poste inconnu"),
            ("role", "All Mid Champions", "middle", SYSTEM_HINT),
            ("supprimer", "All Mid Champions", "", SYSTEM_HINT),
            ("ajouter", "All Mid Champions", "Zed", SYSTEM_HINT),
            ("retirer", "All Mid Champions", "Zed", SYSTEM_HINT),
            ("danse", "All Mid Champions", "", SYSTEM_HINT),
            (
                "ajouter",
                "Mes mids",
                "Teemo",
                "Champion inconnu : « Teemo »",
            ),
            ("danse", "Mes mids", "", "Action inconnue"),
        ] {
            let (notice, reload) = run(&db, action, name, arg).await;
            assert_eq!(notice, message, "{action} {name} {arg}");
            assert!(!reload, "{action} {name} {arg}");
            assert_eq!(pools(&db).await, before, "{action} {name} {arg}");
        }
        assert_eq!(list_settings(&db).await.unwrap(), None);
        // Le pool ouvert reste celui de la demande, même refusée.
        let edited = edit(&db, "ajouter", "Mes mids", "Teemo").await.unwrap();
        assert_eq!(edited.view.selected.unwrap().name, "Mes mids");
    }

    #[tokio::test]
    async fn le_live_coach_recharge_le_pool_par_defaut_edite_jamais_pour_un_poste() {
        let db = base().await;
        run(&db, "creer", "", "A").await;
        run(&db, "creer", "", "B").await;
        // Aucun pool par défaut : rien à recharger.
        assert!(!run(&db, "ajouter", "A", "Ahri").await.1);
        assert!(run(&db, "actif", "A", "").await.1);
        assert!(run(&db, "ajouter", "A", "Zed").await.1);
        assert!(run(&db, "retirer", "A", "Zed").await.1);
        // Un autre pool que le pool par défaut, ou une désignation de poste : non.
        assert!(!run(&db, "ajouter", "B", "Ahri").await.1);
        assert!(!run(&db, "role", "A", "middle").await.1);
        assert!(!run(&db, "role", "B", "top").await.1);
        // Comme le Python, la note « rien à changer » recharge aussi : le pool est bien celui par défaut.
        assert!(run(&db, "ajouter", "A", "Ahri").await.1);
    }

    #[tokio::test]
    async fn un_echec_au_milieu_de_l_edition_n_ecrit_rien() {
        let db = base().await;
        // La copie crée le pool puis écrit ses champions : un doublon fait échouer la seconde étape.
        let broken = Write::Duplicate {
            name: "Copie".to_owned(),
            role: None,
            description: String::new(),
            champions: vec![ChampionId(1), ChampionId(1)],
        };
        assert!(commit(&db, &broken, None).await.is_err());
        assert!(find(&pools(&db).await, "Copie").is_none());
    }

    #[tokio::test]
    async fn une_edition_efface_les_bans_du_pool_et_la_draft_les_recalcule() {
        let db = base().await;
        run(&db, "creer", "", "Mes mids").await;
        run(&db, "ajouter", "Mes mids", "Ahri").await;
        let all = pools(&db).await;
        let id = find(&all, "Mes mids").unwrap().id.unwrap();
        let ban = |rank| PoolBanRow {
            rank,
            champion_id: 3,
            score: 2.0,
            best_response_champion: 1,
            best_response_value: 0.5,
            matchups_count: 1,
        };
        let cache = |db: &Db| {
            let db = db.clone();
            async move { list_pool_bans(&db, id, 10).await.unwrap().len() }
        };

        // Les réglages (pool par défaut, poste) laissent les bans.
        replace_pool_bans(&db, id, &[ban(1)], 0).await.unwrap();
        run(&db, "actif", "Mes mids", "").await;
        run(&db, "role", "Mes mids", "middle").await;
        assert_eq!(cache(&db).await, 1);
        // Une édition du pool les efface ; la copie efface ceux de l'origine, comme le Python.
        run(&db, "ajouter", "Mes mids", "Zed").await;
        assert_eq!(cache(&db).await, 0);
        replace_pool_bans(&db, id, &[ban(1)], 0).await.unwrap();
        run(&db, "dupliquer", "Mes mids", "Copie").await;
        assert_eq!(cache(&db).await, 0);

        // Sans bans en cache, la draft lit « un cache vide » et recalcule : même liste qu'à la volée.
        let matrix = MatchupMatrix::load(&db).await.unwrap();
        let game = GameEvaluator::load(&db, &matrix).await.unwrap();
        let champions = find(&pools(&db).await, "Mes mids")
            .unwrap()
            .champions
            .clone();
        let cached = load_cached(&db, id).await.unwrap();
        assert!(cached.is_empty());
        let request = |cached| BanRequest {
            pool: &champions,
            pool_lane: Some(Role::Middle),
            declared_lane: Some(Role::Middle),
            cached,
        };
        let live = recommendations(&matrix, &game, &request(None), None, 5);
        let empty = Some(cached.as_slice());
        let from_empty_cache = recommendations(&matrix, &game, &request(empty), None, 5);
        assert!(!live.is_empty());
        assert_eq!(from_empty_cache, live);
    }
}
