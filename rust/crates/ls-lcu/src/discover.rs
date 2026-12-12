//! Découverte du client : `lockfile`, puis ligne de commande du processus `LeagueClientUx`.
//!
//! Windows seulement (pas de `LoL` ailleurs) : sous Linux, la découverte rend « client absent ».

use std::fmt;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use ls_domain::config::lcu::PROCESS_SCAN_ABSENT_TTL_S;

/// Identifiants de connexion au client : port local et mot de passe (utilisateur `riot`).
///
/// `Debug` masque le mot de passe ; il n'apparaît dans aucun journal ni aucune erreur.
#[derive(Clone, PartialEq, Eq)]
pub struct Credentials {
    /// Port HTTPS du client sur `127.0.0.1`.
    pub port: u16,
    password: String,
}

impl Credentials {
    /// Identifiants d'un port et d'un mot de passe donnés.
    #[must_use]
    pub fn new(port: u16, password: impl Into<String>) -> Self {
        Self {
            port,
            password: password.into(),
        }
    }

    /// Le mot de passe, pour l'authentification basique (`riot:<mot de passe>`) et rien d'autre.
    #[must_use]
    pub fn password(&self) -> &str {
        &self.password
    }
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credentials")
            .field("port", &self.port)
            .field("password", &"***")
            .finish()
    }
}

/// Lit un `lockfile` : `LeagueClient:PID:PORT:MOT_DE_PASSE:https` (5 champs au moins, comme le Python).
#[must_use]
pub fn parse_lockfile(content: &str) -> Option<Credentials> {
    let parts: Vec<&str> = content.trim().split(':').collect();
    if parts.len() < 5 {
        return None;
    }
    let port = parts[2].parse().ok()?;
    Some(Credentials::new(port, parts[3]))
}

/// Lit la ligne de commande de `LeagueClientUx` (`--app-port=`, `--remoting-auth-token=`).
///
/// Windows tronque les lignes trop longues : un jeton qui finit par `...` est refusé, ce n'est pas un
/// vrai mot de passe tronqué qu'on pourrait utiliser tel quel.
#[must_use]
pub fn parse_command_line(args: &[String]) -> Option<Credentials> {
    let mut port = None;
    let mut password = None;
    for arg in args {
        if let Some(value) = arg.strip_prefix("--app-port=") {
            port = value.parse::<u16>().ok();
        } else if let Some(token) = arg.strip_prefix("--remoting-auth-token=") {
            password = (!token.ends_with("...")).then(|| token.to_string());
        }
    }
    Some(Credentials::new(port.filter(|p| *p != 0)?, password?))
}

/// Premier `lockfile` lisible et valide parmi `paths`.
pub(crate) fn from_lockfiles(paths: &[PathBuf]) -> Option<Credentials> {
    paths
        .iter()
        .find_map(|path| parse_lockfile(&std::fs::read_to_string(path).ok()?))
}

/// Emplacements connus du `lockfile` : `C:\Riot Games\League of Legends` et le dossier local de
/// l'utilisateur (`%LOCALAPPDATA%`).
#[cfg(windows)]
pub(crate) fn lockfile_paths() -> Vec<PathBuf> {
    let relative = std::path::Path::new("Riot Games")
        .join("League of Legends")
        .join("lockfile");
    let mut paths = vec![PathBuf::from(r"C:\Riot Games\League of Legends\lockfile")];
    if let Some(dirs) = directories::BaseDirs::new() {
        paths.push(dirs.data_local_dir().join(relative));
    }
    paths
}

/// Pas de `LoL` hors Windows : aucun `lockfile` à chercher.
#[cfg(unix)]
pub(crate) fn lockfile_paths() -> Vec<PathBuf> {
    Vec::new()
}

/// Cherche le processus `LeagueClientUx` et lit sa ligne de commande (1 s de CPU : bloquant).
#[cfg(windows)]
fn scan_processes() -> Option<Credentials> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

    let mut system = System::new().ok()?;
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_cmd(UpdateKind::Always),
    );
    system
        .processes()
        .values()
        .filter(|process| process.name().to_string_lossy().contains("LeagueClientUx"))
        .find_map(|process| {
            let args: Vec<String> = process
                .cmd()
                .iter()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect();
            parse_command_line(&args)
        })
}

/// Pas de `LoL` hors Windows : aucun processus à chercher.
#[cfg(unix)]
fn scan_processes() -> Option<Credentials> {
    None
}

/// Délai pendant lequel un parcours des processus vide n'est pas refait.
#[derive(Debug)]
struct ScanGate {
    absent_until: Mutex<Option<Instant>>,
}

impl ScanGate {
    const fn new() -> Self {
        Self {
            absent_until: Mutex::new(None),
        }
    }

    /// Vrai si un parcours est permis à l'instant `now`.
    fn allows(&self, now: Instant) -> bool {
        let guard = self
            .absent_until
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.is_none_or(|until| now >= until)
    }

    /// Un parcours vient de ne rien trouver : le suivant attend `ttl`.
    fn mark_absent(&self, now: Instant, ttl: Duration) {
        let mut guard = self
            .absent_until
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *guard = Some(now + ttl);
    }
}

/// Partagé par tout le processus, comme `_process_scan_absent_until` du Python.
static SCAN_GATE: ScanGate = ScanGate::new();

/// Identifiants du client en cours : le `lockfile` est lu à chaque appel, le parcours des processus
/// seulement s'il ne s'est pas rendu vide depuis `PROCESS_SCAN_ABSENT_TTL_S`.
pub async fn credentials() -> Option<Credentials> {
    if let Some(found) = from_lockfiles(&lockfile_paths()) {
        return Some(found);
    }
    if !SCAN_GATE.allows(Instant::now()) {
        return None;
    }
    let found = tokio::task::spawn_blocking(scan_processes)
        .await
        .ok()
        .flatten();
    if found.is_none() {
        SCAN_GATE.mark_absent(
            Instant::now(),
            Duration::from_secs_f64(PROCESS_SCAN_ABSENT_TTL_S),
        );
    }
    found
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::path::Path;

    use super::*;

    fn lockfile_in(dir: &Path) -> PathBuf {
        dir.join("lockfile")
    }

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn lockfile_valide() {
        let c = parse_lockfile("LeagueClient:1234:54321:s3cr3t:https\n").unwrap();
        assert_eq!(c.port, 54321);
        assert_eq!(c.password(), "s3cr3t");
    }

    #[test]
    fn lockfile_invalide() {
        assert!(parse_lockfile("").is_none());
        assert!(parse_lockfile("LeagueClient:1234:54321:s3cr3t").is_none());
        assert!(parse_lockfile("LeagueClient:1234:port:s3cr3t:https").is_none());
        assert!(parse_lockfile("LeagueClient:1234:99999:s3cr3t:https").is_none());
    }

    #[test]
    fn ligne_de_commande_valide() {
        let c = parse_command_line(&args(&[
            "LeagueClientUx.exe",
            "--riotclient-auth-token=autre",
            "--app-port=51234",
            "--remoting-auth-token=jeton_ok-123",
        ]))
        .unwrap();
        assert_eq!(c.port, 51234);
        assert_eq!(c.password(), "jeton_ok-123");
    }

    #[test]
    fn jeton_tronque_refuse() {
        let tronque = args(&["--app-port=51234", "--remoting-auth-token=abcdef..."]);
        assert!(parse_command_line(&tronque).is_none());
    }

    #[test]
    fn ligne_de_commande_incomplete() {
        assert!(parse_command_line(&args(&["--app-port=51234"])).is_none());
        assert!(parse_command_line(&args(&["--remoting-auth-token=abc"])).is_none());
        assert!(
            parse_command_line(&args(&["--app-port=0", "--remoting-auth-token=abc"])).is_none()
        );
        assert!(parse_command_line(&[]).is_none());
    }

    #[test]
    fn debug_masque_le_mot_de_passe() {
        let c = Credentials::new(1234, "s3cr3t-mdp");
        let texte = format!("{c:?}");
        assert!(!texte.contains("s3cr3t-mdp"), "{texte}");
        assert!(texte.contains("1234"));
    }

    #[test]
    fn lockfile_lu_sur_disque() {
        let dir = tempfile::tempdir().unwrap();
        let invalide = lockfile_in(dir.path());
        std::fs::write(&invalide, "pas un lockfile").unwrap();
        let valide_dir = tempfile::tempdir().unwrap();
        let valide = lockfile_in(valide_dir.path());
        std::fs::write(&valide, "LeagueClient:1:2999:mdp:https").unwrap();
        let absent = dir.path().join("absent");

        // Un fichier absent ou invalide passe au suivant.
        let c = from_lockfiles(&[absent.clone(), invalide.clone(), valide]).unwrap();
        assert_eq!(c.port, 2999);
        assert!(from_lockfiles(&[absent, invalide]).is_none());
    }

    #[test]
    fn emplacements_du_lockfile_par_systeme() {
        let paths = lockfile_paths();
        if cfg!(windows) {
            assert!(
                paths
                    .iter()
                    .any(|p| p.ends_with("League of Legends/lockfile"))
            );
        } else {
            assert!(paths.is_empty());
        }
    }

    #[test]
    fn un_parcours_vide_n_est_pas_refait_avant_le_delai() {
        let gate = ScanGate::new();
        let t0 = Instant::now();
        assert!(gate.allows(t0));
        gate.mark_absent(t0, Duration::from_secs(30));
        assert!(!gate.allows(t0 + Duration::from_secs(29)));
        assert!(gate.allows(t0 + Duration::from_secs(30)));
    }
}
