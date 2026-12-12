//! Exécution d'une tâche de la boucle : elle survit à ses `panic` et garde son état.

use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::time::Duration;

use futures::FutureExt;
use ls_domain::config::lcu::TASK_RESTART_S;
use tokio::sync::watch;

use crate::shared::Shared;

/// Une tâche de la boucle : un pas à la fois.
pub trait Step: Send {
    /// Nom de la tâche, pour les alertes.
    fn name(&self) -> &'static str;

    /// Un pas ; rend l'attente avant le suivant. Ne rend jamais d'erreur : chaque tâche annonce les
    /// siennes.
    fn step(&mut self) -> impl Future<Output = Duration> + Send;
}

/// Attend que l'arrêt soit demandé (ou que son émetteur ait disparu).
async fn stopped(stop: &mut watch::Receiver<bool>) {
    let _ = stop.wait_for(|stop| *stop).await;
}

/// Rejoue `task` jusqu'à l'arrêt. Un pas qui panique est annoncé, puis la tâche repart après
/// `TASK_RESTART_S` avec l'état qu'elle avait : relancée à neuf, la draft survolerait une seconde fois et
/// l'après-partie perdrait l'écran de fin.
pub async fn serve<T: Step>(mut task: T, shared: Arc<Shared>, mut stop: watch::Receiver<bool>) {
    let mut failing = false;
    loop {
        let pause = tokio::select! {
            biased;
            () = stopped(&mut stop) => return,
            done = AssertUnwindSafe(task.step()).catch_unwind() => match done {
                Ok(pause) => {
                    failing = false;
                    pause
                }
                Err(panic) => {
                    if !failing {
                        shared.alert(format!("Live Coach, {} relancé : {}", task.name(), reason(&*panic)));
                    }
                    failing = true;
                    Duration::from_secs_f64(TASK_RESTART_S)
                }
            },
        };
        tokio::select! {
            () = stopped(&mut stop) => return,
            () = tokio::time::sleep(pause) => {}
        }
    }
}

/// Message d'un `panic`.
fn reason(panic: &(dyn std::any::Any + Send)) -> &str {
    panic
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| panic.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("erreur inconnue")
}
