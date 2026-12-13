//! Écran Stratégies : ouvrir une stratégie, la choisir, la dupliquer, la régler et la supprimer
//! (`/strategies` et `/strategies/{action}` du client Python, mêmes refus, mêmes messages).
//!
//! Un refus de l'action s'affiche dans le corps de l'écran (le `notice` de la vue, comme le 200 du Python),
//! jamais en erreur. Chaque action écrit en une seule transaction. Le Live Coach recharge ses réglages
//! quand la stratégie active change, ou quand la sienne est modifiée ou supprimée.
//!
//! Les stratégies perso sont en base, triées par nom : une copie ne se range donc pas en fin de liste
//! (écart avec le Python, qui garde l'ordre de création).

use std::collections::HashMap;
use std::hash::BuildHasher;

use ls_db::repo::settings::{
    StrategyRow, delete_strategy, insert_strategies, list_settings, list_strategies,
    set_active_strategy_in, update_strategy,
};
use ls_db::{Db, DbError};
use ls_domain::config::analysis::{STRATEGY_DEFAULT, STRATEGY_MAX_COUNT};
use ls_domain::view::{Refusal, StrategiesView};
use ls_live::Command;
use ls_model::casefold;
use ls_model::strategy::{
    Strategy, StrategyError, WEIGHTS, all_strategies, find_strategy, strategy_from_dict,
};
use serde_json::{Map, Value, json};
use tauri::State;

use crate::state::AppState;
use crate::views::strategies::{self as screen, TERM_LABELS, custom_of, named, weight_of};

/// Le refus d'une modification ou d'une suppression d'une stratégie système.
const SYSTEM_HINT: &str = "Stratégie système : duplique-la pour la modifier";
/// Le refus de dupliquer l'arbre.
const TREE_HINT: &str = "La stratégie Arbre ne se duplique pas";

/// Ce que l'action écrit en base.
#[derive(Debug, Clone, PartialEq)]
enum Write {
    /// Choisit la stratégie active.
    Active(String),
    /// Crée une stratégie perso.
    Add(StrategyRow),
    /// Règle une stratégie perso.
    Update(StrategyRow),
    /// Supprime une stratégie perso ; `reset` : c'était l'active, la stratégie par défaut la remplace.
    Delete { name: String, reset: bool },
}

/// Ce que décide une action : l'écriture, la note affichée, la stratégie à ouvrir ensuite (`None` après une
/// suppression).
#[derive(Debug, Clone, PartialEq)]
struct Decision {
    write: Write,
    notice: String,
    selected: Option<String>,
}

/// Les stratégies lues en base : le nom de l'active (brut) et les stratégies perso.
async fn read_state(db: &Db) -> Result<(Option<String>, Vec<Strategy>), Refusal> {
    let unread = |what: &str, error: DbError| {
        tracing::warn!("[ALERTE] {what} : {error}");
        Refusal::new(format!("{what} : {error}"))
    };
    let active = list_settings(db)
        .await
        .map_err(|error| unread("Réglages non lus", error))?
        .and_then(|row| row.active_strategy);
    let rows = list_strategies(db)
        .await
        .map_err(|error| unread("Stratégies non lues", error))?;
    Ok((active, custom_of(&rows)))
}

fn row_of(strategy: &Strategy) -> StrategyRow {
    StrategyRow {
        name: strategy.name.clone(),
        force: strategy.force,
        duel: strategy.duel,
        other: strategy.other,
        synergy: strategy.synergy,
        mastery: strategy.mastery,
        search: strategy.search,
    }
}

/// La stratégie perso validée par `strategy_from_dict`, ou le refus « Stratégie refusée : … ».
///
/// Un poids qui n'est pas fini ne passe pas par le JSON : il est refusé ici, après les poids qui le
/// précèdent (même ordre de contrôle que le Python).
fn validated(name: &str, weights: &[f64; 5], search: bool) -> Result<Strategy, Refusal> {
    let refused = |error: StrategyError| Refusal::new(format!("Stratégie refusée : {error}"));
    if let Some(bad) = weights.iter().position(|weight| !weight.is_finite()) {
        let mut raw = Map::new();
        raw.insert("name".to_owned(), json!(name));
        for (key, weight) in WEIGHTS.into_iter().zip(weights).take(bad) {
            raw.insert(key.to_owned(), json!(weight));
        }
        for key in &WEIGHTS[bad..] {
            raw.insert((*key).to_owned(), json!(0.5));
        }
        // Le nom et les poids d'avant se jugent d'abord ; au pire, le poids fini suivant est la valeur 0,5.
        strategy_from_dict(&raw).map_err(refused)?;
        return Err(refused(StrategyError::WeightNotFinite(WEIGHTS[bad])));
    }
    let mut raw = Map::new();
    raw.insert("name".to_owned(), json!(name));
    for (key, weight) in WEIGHTS.into_iter().zip(weights) {
        raw.insert(key.to_owned(), json!(weight));
    }
    raw.insert("search".to_owned(), Value::Bool(search));
    strategy_from_dict(&raw).map_err(refused)
}

/// Applique `action` en mémoire (`edit` de `strategies.py`).
///
/// # Errors
///
/// [`Refusal`] : action inconnue, stratégie inconnue ou système, validation.
fn decide<S: BuildHasher>(
    active_raw: Option<&str>,
    custom: &[Strategy],
    action: &str,
    name: &str,
    form: &HashMap<String, String, S>,
) -> Result<Decision, Refusal> {
    let everything = all_strategies(custom);
    let current = named(&everything, name);
    if action == "actif" {
        let current = current.ok_or_else(|| Refusal::new("Stratégie inconnue"))?;
        return Ok(Decision {
            write: Write::Active(current.name.clone()),
            notice: format!(
                "Stratégie active : « {} » (dans la draft en cours)",
                current.name
            ),
            selected: Some(current.name.clone()),
        });
    }
    if !matches!(action, "dupliquer" | "modifier" | "supprimer") {
        return Err(Refusal::new("Action inconnue"));
    }
    let current = current.ok_or_else(|| Refusal::new("Stratégie inconnue"))?;

    if action == "dupliquer" {
        if current.tree {
            return Err(Refusal::new(TREE_HINT));
        }
        if everything.len() >= STRATEGY_MAX_COUNT {
            return Err(Refusal::new(format!(
                "{STRATEGY_MAX_COUNT} stratégies au plus : supprime-en une avant d'en dupliquer"
            )));
        }
        let weights = WEIGHTS.map(|key| weight_of(current, key));
        let copy = validated(
            form.get("nom").map_or("", String::as_str),
            &weights,
            current.search,
        )?;
        if named(&everything, &copy.name).is_some() {
            return Err(Refusal::new("Nom déjà pris"));
        }
        return Ok(Decision {
            notice: format!("« {} » dupliqué en « {} »", current.name, copy.name),
            selected: Some(copy.name.clone()),
            write: Write::Add(row_of(&copy)),
        });
    }

    if current.system {
        return Err(Refusal::new(SYSTEM_HINT));
    }

    if action == "modifier" {
        let mut weights = [0.0; 5];
        for ((slot, key), (_, label)) in weights.iter_mut().zip(WEIGHTS).zip(TERM_LABELS) {
            *slot = form
                .get(key)
                .and_then(|text| text.trim().parse::<f64>().ok())
                .ok_or_else(|| Refusal::new(format!("le poids « {label} » doit être un nombre")))?;
        }
        let search = form.get("search").is_some_and(|text| text == "1");
        let edited = validated(&current.name, &weights, search)?;
        return Ok(Decision {
            notice: format!("Stratégie « {} » enregistrée", current.name),
            selected: Some(current.name.clone()),
            write: Write::Update(row_of(&edited)),
        });
    }

    // supprimer : la stratégie active revient à la stratégie par défaut.
    Ok(Decision {
        notice: format!("Stratégie « {} » supprimée", current.name),
        selected: None,
        write: Write::Delete {
            name: current.name.clone(),
            reset: find_strategy(active_raw, custom).name == current.name,
        },
    })
}

/// Écrit la décision en une seule transaction : un échec au milieu n'écrit rien.
async fn commit(db: &Db, write: &Write) -> Result<(), DbError> {
    let mut tx = db.begin().await?;
    match write {
        Write::Active(name) => set_active_strategy_in(&mut tx, name).await?,
        Write::Add(row) => insert_strategies(&mut tx, std::slice::from_ref(row)).await?,
        Write::Update(row) => update_strategy(&mut tx, row).await?,
        Write::Delete { name, reset } => {
            delete_strategy(&mut tx, name).await?;
            if *reset {
                set_active_strategy_in(&mut tx, STRATEGY_DEFAULT).await?;
            }
        }
    }
    tx.commit().await?;
    Ok(())
}

/// Le résultat d'une action : l'écran à jour, et si le Live Coach doit recharger ses réglages.
#[derive(Debug)]
pub struct Edited {
    /// L'écran, avec la note de l'action ou son refus.
    pub view: StrategiesView,
    /// Le Live Coach recharge ses réglages à la prochaine draft.
    pub reload: bool,
}

/// Applique une action à une stratégie et rend l'écran, avec la note de l'action ou son refus.
///
/// # Errors
///
/// [`Refusal`] si la base est illisible : un refus de l'action est dans le `notice` de la vue.
pub async fn edit<S: BuildHasher>(
    db: &Db,
    action: &str,
    name: &str,
    form: &HashMap<String, String, S>,
) -> Result<Edited, Refusal> {
    let (active_raw, custom) = read_state(db).await?;
    let was_active = find_strategy(active_raw.as_deref(), &custom).name;
    let saved = match decide(active_raw.as_deref(), &custom, action, name, form) {
        Err(refusal) => Err(refusal.message),
        Ok(decision) => match commit(db, &decision.write).await {
            Ok(()) => Ok((decision.notice, decision.selected)),
            Err(error) => {
                tracing::warn!("[ALERTE] Stratégie non écrite : {error}");
                Err("Préférences non enregistrées".to_owned())
            }
        },
    };
    let (notice, selected, reload) = match saved {
        Ok((notice, selected)) => {
            let touches_active = action == "actif"
                || (matches!(action, "modifier" | "supprimer")
                    && casefold(&was_active) == casefold(name));
            (notice, selected, touches_active)
        }
        Err(notice) => (notice, Some(name.to_owned()), false),
    };
    let (active_raw, custom) = read_state(db).await?;
    Ok(Edited {
        view: screen::strategies_view(
            active_raw.as_deref(),
            &custom,
            selected.as_deref(),
            Some(notice),
        ),
        reload,
    })
}

/// L'écran Stratégies : la stratégie `nom` ouverte (l'active à défaut).
///
/// # Errors
///
/// [`Refusal`] si la base est illisible.
pub async fn view_of(db: &Db, nom: Option<&str>) -> Result<StrategiesView, Refusal> {
    let (active_raw, custom) = read_state(db).await?;
    Ok(screen::strategies_view(
        active_raw.as_deref(),
        &custom,
        nom,
        None,
    ))
}

/// La stratégie `nom` ouverte (l'active à défaut), avec la liste des stratégies.
#[tauri::command]
pub(crate) async fn strategies_view(
    state: State<'_, AppState>,
    nom: Option<String>,
) -> Result<StrategiesView, Refusal> {
    view_of(&state.shared.db, nom.as_deref()).await
}

/// Choisit la stratégie active (`actif`), duplique, règle (`modifier`) ou supprime une stratégie ; `form`
/// est le corps du formulaire (`nom` de la copie, poids et `search`).
#[tauri::command]
pub(crate) async fn strategy_edit(
    state: State<'_, AppState>,
    action: String,
    name: String,
    form: HashMap<String, String>,
) -> Result<StrategiesView, Refusal> {
    let edited = edit(&state.shared.db, &action, &name, &form).await?;
    if edited.reload {
        state.shared.command(Command::Reload);
    }
    Ok(edited.view)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn form(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    const GOOD: [(&str, &str); 5] = [
        ("force", "1"),
        ("duel", "1"),
        ("other", "1"),
        ("synergy", "1"),
        ("mastery", "1"),
    ];

    /// Les cinq poids à 1, sauf `key`.
    fn weights_with(key: &'static str, value: &'static str) -> Vec<(&'static str, &'static str)> {
        GOOD.iter()
            .map(|&(name, old)| (name, if name == key { value } else { old }))
            .collect()
    }

    /// Une action : la note de la vue et si le Live Coach doit recharger.
    async fn run(db: &Db, action: &str, name: &str, fields: &[(&str, &str)]) -> (String, bool) {
        let edited = edit(db, action, name, &form(fields)).await.unwrap();
        (edited.view.notice.unwrap(), edited.reload)
    }

    async fn customs(db: &Db) -> Vec<StrategyRow> {
        list_strategies(db).await.unwrap()
    }

    #[tokio::test]
    async fn chaque_action_ecrit_en_base_et_le_dit() {
        let db = Db::open_in_memory().await.unwrap();
        let (notice, reload) = run(&db, "dupliquer", "complet", &[("nom", "  Ma copie ")]).await;
        assert_eq!(notice, "« Complet » dupliqué en « Ma copie »");
        assert!(!reload);
        let rows = customs(&db).await;
        assert_eq!(rows.len(), 1);
        assert!(rows[0].search && (rows[0].synergy - 1.0).abs() < f64::EPSILON);

        // Régler une stratégie qui n'est pas l'active ne recharge rien.
        let weights = [
            ("force", "2.5"),
            ("duel", "0"),
            ("other", "1"),
            ("synergy", "0.25"),
            ("mastery", "3"),
        ];
        let (notice, reload) = run(&db, "modifier", "Ma copie", &weights).await;
        assert_eq!(notice, "Stratégie « Ma copie » enregistrée");
        assert!(!reload);
        let row = &customs(&db).await[0];
        assert_eq!(
            (row.force, row.duel, row.mastery, row.search),
            (2.5, 0.0, 3.0, false)
        );

        let (notice, reload) = run(&db, "actif", "ma COPIE", &[]).await;
        assert_eq!(
            notice,
            "Stratégie active : « Ma copie » (dans la draft en cours)"
        );
        assert!(reload);
        let active = list_settings(&db).await.unwrap().unwrap().active_strategy;
        assert_eq!(active.as_deref(), Some("Ma copie"));
        // Régler l'active recharge, supprimer l'active ramène la stratégie par défaut.
        assert!(run(&db, "modifier", "Ma copie", &weights).await.1);
        let (notice, reload) = run(&db, "supprimer", "Ma copie", &[]).await;
        assert_eq!(notice, "Stratégie « Ma copie » supprimée");
        assert!(reload && customs(&db).await.is_empty());
        let view = view_of(&db, None).await.unwrap();
        assert_eq!(view.active, "Arbre");
        assert_eq!(view.selected.name, "Arbre");
    }

    #[tokio::test]
    async fn chaque_refus_est_rendu_dans_l_ecran_sans_rien_ecrire() {
        let db = Db::open_in_memory().await.unwrap();
        run(&db, "dupliquer", "Simple", &[("nom", "Ma copie")]).await;
        let before = customs(&db).await;
        let settings = list_settings(&db).await.unwrap();
        let good = GOOD;
        let with = |key, value| weights_with(key, value);
        let long = "x".repeat(15);
        for (action, name, fields, message) in [
            ("actif", "Absente", vec![], "Stratégie inconnue"),
            (
                "dupliquer",
                "Absente",
                vec![("nom", "A")],
                "Stratégie inconnue",
            ),
            ("danse", "Absente", vec![], "Action inconnue"),
            ("dupliquer", "Arbre", vec![("nom", "A")], TREE_HINT),
            ("modifier", "Simple", good.to_vec(), SYSTEM_HINT),
            ("supprimer", "Counter", vec![], SYSTEM_HINT),
            (
                "dupliquer",
                "Simple",
                vec![],
                "Stratégie refusée : le nom de la stratégie est vide",
            ),
            (
                "dupliquer",
                "Simple",
                vec![("nom", long.as_str())],
                "Stratégie refusée : le nom fait plus de 14 caractères",
            ),
            (
                "dupliquer",
                "Simple",
                vec![("nom", "complet")],
                "Stratégie refusée : « complet » est le nom d'une stratégie de base",
            ),
            (
                "dupliquer",
                "Simple",
                vec![("nom", "MA COPIE")],
                "Nom déjà pris",
            ),
            (
                "modifier",
                "Ma copie",
                with("duel", "abc"),
                "le poids « Duel de lane » doit être un nombre",
            ),
            (
                "modifier",
                "Ma copie",
                with("force", ""),
                "le poids « Force » doit être un nombre",
            ),
            (
                "modifier",
                "Ma copie",
                with("mastery", "3.5"),
                "Stratégie refusée : le poids « mastery » doit être entre 0 et 3",
            ),
            (
                "modifier",
                "Ma copie",
                with("other", "-0.25"),
                "Stratégie refusée : le poids « other » doit être entre 0 et 3",
            ),
            (
                "modifier",
                "Ma copie",
                with("synergy", "nan"),
                "Stratégie refusée : le poids « synergy » n'est pas un nombre fini",
            ),
            (
                "modifier",
                "Ma copie",
                [
                    ("force", "0"),
                    ("duel", "0"),
                    ("other", "0"),
                    ("synergy", "0"),
                    ("mastery", "0"),
                ]
                .to_vec(),
                "Stratégie refusée : au moins un poids doit être non nul",
            ),
        ] {
            let (notice, reload) = run(&db, action, name, &fields).await;
            assert_eq!(notice, message, "{action} {name} {fields:?}");
            assert!(!reload, "{action} {name} {fields:?}");
            assert_eq!(customs(&db).await, before, "{action} {name}");
            assert_eq!(list_settings(&db).await.unwrap(), settings);
        }
        // La stratégie ouverte reste celle de la demande, même refusée.
        let edited = edit(&db, "modifier", "Ma copie", &form(&[])).await.unwrap();
        assert_eq!(edited.view.selected.name, "Ma copie");
    }

    #[tokio::test]
    async fn six_strategies_au_plus_et_un_poids_non_fini_apres_un_poids_hors_bornes() {
        let db = Db::open_in_memory().await.unwrap();
        run(&db, "dupliquer", "Simple", &[("nom", "A")]).await;
        run(&db, "dupliquer", "Simple", &[("nom", "B")]).await;
        assert_eq!(customs(&db).await.len(), 2);
        let (notice, _) = run(&db, "dupliquer", "Simple", &[("nom", "C")]).await;
        assert_eq!(
            notice,
            "6 stratégies au plus : supprime-en une avant d'en dupliquer"
        );
        assert_eq!(customs(&db).await.len(), 2);
        let weights = [
            ("force", "9"),
            ("duel", "inf"),
            ("other", "1"),
            ("synergy", "1"),
            ("mastery", "1"),
        ];
        assert_eq!(
            run(&db, "modifier", "A", &weights).await.0,
            "Stratégie refusée : le poids « force » doit être entre 0 et 3"
        );
    }
}
