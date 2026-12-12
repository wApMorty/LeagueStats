//! Racine Riot épinglée : la seule autorité acceptée pour le client et la Live Client API.

use std::sync::Arc;

use rustls::pki_types::CertificateDer;
use rustls::pki_types::pem::PemObject;
use rustls::{ClientConfig, RootCertStore};

use crate::error::LcuError;

/// Racine « `LoL` Game Engineering Certificate Authority » de Riot (PEM). Empreinte SHA-256 :
/// `CA:8C:9D:32:5B:4C:DC:46:4C:6C:94:A5:85:C8:5E:91:EC:23:D4:0B:A5:BF:3A:E2:82:2B:95:1A:4A:50:4E:A3`.
pub const RIOT_ROOT_PEM: &[u8] = include_bytes!("../riotgames.pem");

/// La racine Riot, prête pour `reqwest::ClientBuilder::tls_certs_only`.
///
/// # Errors
///
/// `Root` si le PEM embarqué est illisible.
pub fn riot_root() -> Result<reqwest::Certificate, LcuError> {
    reqwest::Certificate::from_pem(RIOT_ROOT_PEM).map_err(LcuError::Root)
}

/// Configuration rustls du `WebSocket` : la racine Riot comme seule racine (ni magasin du système, ni
/// racines du web), fournisseur crypto `aws-lc-rs` choisi ici, comme `reqwest`.
///
/// # Errors
///
/// `Tls` si le PEM embarqué ou la configuration est refusé par rustls.
pub(crate) fn riot_tls_config() -> Result<Arc<ClientConfig>, LcuError> {
    let tls = |e: &dyn std::fmt::Display| LcuError::Tls(e.to_string());
    let der = CertificateDer::from_pem_slice(RIOT_ROOT_PEM).map_err(|e| tls(&e))?;
    let mut roots = RootCertStore::empty();
    roots.add(der).map_err(|e| tls(&e))?;
    let config = ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|e| tls(&e))?
    .with_root_certificates(roots)
    .with_no_client_auth();
    Ok(Arc::new(config))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// La racine est en X.509 v1 : rustls doit l'accepter comme ancre.
    #[test]
    fn la_racine_v1_est_acceptee_par_rustls() {
        assert!(riot_tls_config().is_ok());
    }

    #[test]
    fn la_racine_embarquee_se_lit() {
        assert!(riot_root().is_ok());
    }
}
