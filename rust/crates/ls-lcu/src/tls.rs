//! Racine Riot épinglée : la seule autorité acceptée pour le client et la Live Client API.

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_racine_embarquee_se_lit() {
        assert!(riot_root().is_ok());
    }
}
