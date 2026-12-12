//! Préférences de l'interface : le réglage Motion (`/prefs/motion` du client Python), gardé dans la
//! ligne `settings` de la base.

use ls_db::Db;
use ls_db::repo::settings::{list_settings, set_motion as save_motion};
use ls_domain::config::client::{MOTION_DEFAULT, MOTION_MODES};
use ls_domain::view::Refusal;
use tauri::State;

use crate::state::AppState;

/// Le mode enregistré ; le défaut s'il est absent, inconnu, ou la base illisible (`load_motion`).
async fn read_motion(db: &Db) -> String {
    let saved = match list_settings(db).await {
        Ok(row) => row.and_then(|row| row.motion),
        Err(error) => {
            tracing::warn!("[ALERTE] Réglage Motion non lu : {error}");
            None
        }
    };
    saved
        .filter(|mode| MOTION_MODES.iter().any(|(known, _)| known == mode))
        .unwrap_or_else(|| MOTION_DEFAULT.to_owned())
}

/// Mémorise `mode` s'il est connu.
async fn write_motion(db: &Db, mode: &str) -> Result<(), Refusal> {
    if !MOTION_MODES.iter().any(|(known, _)| *known == mode) {
        return Err(Refusal::new(format!("Mode Motion inconnu : {mode}")));
    }
    save_motion(db, mode).await.map_err(|error| {
        tracing::warn!("[ALERTE] Réglage Motion non enregistré : {error}");
        Refusal::new("Préférences non enregistrées")
    })
}

/// Le réglage Motion (`systeme`, `complet` ou `reduit`).
#[tauri::command]
pub(crate) async fn get_motion(state: State<'_, AppState>) -> Result<String, Refusal> {
    Ok(read_motion(&state.shared.db).await)
}

/// Mémorise le réglage Motion.
#[tauri::command]
pub(crate) async fn set_motion(state: State<'_, AppState>, mode: String) -> Result<(), Refusal> {
    write_motion(&state.shared.db, &mode).await
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn le_mode_par_defaut_puis_celui_qui_est_enregistre() {
        let db = Db::open_in_memory().await.unwrap();
        assert_eq!(read_motion(&db).await, "complet");
        write_motion(&db, "reduit").await.unwrap();
        assert_eq!(read_motion(&db).await, "reduit");
        write_motion(&db, "systeme").await.unwrap();
        assert_eq!(read_motion(&db).await, "systeme");
    }

    #[tokio::test]
    async fn un_mode_inconnu_est_refuse_sans_rien_ecrire() {
        let db = Db::open_in_memory().await.unwrap();
        write_motion(&db, "reduit").await.unwrap();
        let refused = write_motion(&db, "turbo").await.unwrap_err();
        assert!(refused.message.contains("turbo"));
        assert_eq!(read_motion(&db).await, "reduit");
    }

    #[tokio::test]
    async fn un_mode_inconnu_en_base_vaut_le_defaut() {
        let db = Db::open_in_memory().await.unwrap();
        save_motion(&db, "ancien").await.unwrap();
        assert_eq!(read_motion(&db).await, "complet");
    }
}
