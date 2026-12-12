//! Une fonction typée par commande de l'application.

use ls_domain::view::{ClientStatus, Refusal};

use crate::backend::{Backend, Current};

/// Phase de jeu et état du client `LoL`.
///
/// # Errors
///
/// [`Refusal`] si l'application ne répond pas.
pub async fn client_status() -> Result<ClientStatus, Refusal> {
    Current::invoke("client_status", &()).await
}
