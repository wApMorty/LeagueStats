//! Images de Data Dragon servies aux écrans depuis un cache disque (`src/client/assets.py`).
//!
//! Le premier accès télécharge, les suivants lisent le disque : hors ligne, le cache seul répond, et une
//! image absente rend un emplacement neutre, jamais une erreur dans la page. Seuls les noms de
//! [`ls_domain::ddragon`] sont acceptés : l'écran ne désigne jamais une adresse. Tout s'écrit dans le
//! dossier du cache, rien ailleurs.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::PoisonError;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use anyhow::Context as _;
use ls_domain::config::client::{
    ASSETS_BROWSER_CACHE_S, ASSETS_RETRY_S, ASSETS_TIMEOUT_S, ASSETS_VERSIONS_TTL_S, DDRAGON_LOCALE,
};
use ls_domain::ddragon::{Kind, is_version, media_type, parse_asset_path};

/// Image neutre (`GIF` 1×1 transparent) pour une image introuvable.
const PLACEHOLDER: [u8; 43] = [
    0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x01, 0x00, 0x01, 0x00, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00,
    0xff, 0xff, 0xff, 0x21, 0xf9, 0x04, 0x01, 0x00, 0x00, 0x00, 0x00, 0x2c, 0x00, 0x00, 0x00, 0x00,
    0x01, 0x00, 0x01, 0x00, 0x00, 0x02, 0x02, 0x44, 0x01, 0x00, 0x3b,
];

/// Nom du fichier des versions, dans le cache.
const VERSIONS_FILE: &str = "versions.json";

/// Un champion de Data Dragon : identifiant Riot, id du portrait et nom affiché.
pub(crate) type DdragonChampion = (i64, String, String);

/// Un objet de Data Dragon : son nom, son coût d'assemblage et ses composants (`Assets.items()`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemInfo {
    /// Nom affiché.
    pub name: String,
    /// Coût d'assemblage, composants non compris.
    pub base: i64,
    /// Identifiants des composants.
    pub parts: Vec<i64>,
}

/// Les objets de Data Dragon par identifiant.
pub type Items = HashMap<i64, ItemInfo>;

/// Réponse à une demande d'image, prête à devenir une réponse `HTTP`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Served {
    /// Code `HTTP`.
    pub status: u16,
    /// En-tête `Content-Type`.
    pub media_type: &'static str,
    /// En-tête `Cache-Control`.
    pub cache_control: String,
    /// Contenu.
    pub body: Vec<u8>,
}

/// Cache disque de Data Dragon ; utilisable depuis plusieurs tâches à la fois.
#[derive(Debug)]
pub(crate) struct Assets {
    dir: PathBuf,
    base: String,
    client: reqwest::Client,
    /// Délai avant de retenter un téléchargement échoué.
    pub(crate) retry: Duration,
    /// Adresse échouée, et l'instant avant lequel elle n'est pas retentée.
    failed: Mutex<HashMap<String, Instant>>,
    partials: AtomicU64,
    /// Les champions lus, par version de Data Dragon (`Assets._memo`).
    champions: Mutex<Option<(String, Arc<Vec<DdragonChampion>>)>>,
    /// Les arbres de runes lus, par version de Data Dragon.
    runes: Mutex<Option<(String, Arc<Vec<serde_json::Value>>)>>,
    /// Les objets lus, par version de Data Dragon.
    items: Mutex<Option<(String, Arc<Items>)>>,
}

impl Assets {
    /// Cache dans `dir`, alimenté par le Data Dragon de `base`.
    ///
    /// # Errors
    ///
    /// Client `HTTP` non construit (TLS indisponible, par exemple).
    pub(crate) fn new(dir: PathBuf, base: &str) -> anyhow::Result<Self> {
        let client = reqwest::Client::builder()
            .use_rustls_tls()
            .timeout(Duration::from_secs_f64(ASSETS_TIMEOUT_S))
            .build()
            .context("client HTTP des images")?;
        Ok(Self {
            dir,
            base: base.trim_end_matches('/').to_owned(),
            client,
            retry: Duration::from_secs_f64(ASSETS_RETRY_S),
            failed: Mutex::new(HashMap::new()),
            partials: AtomicU64::new(0),
            champions: Mutex::new(None),
            runes: Mutex::new(None),
            items: Mutex::new(None),
        })
    }

    /// Répond à la demande du chemin `/<sorte>/<nom>`.
    pub(crate) async fn serve(&self, path: &str) -> Served {
        let Some((kind, name)) = parse_asset_path(path) else {
            return Served {
                status: 404,
                media_type: "application/json",
                cache_control: "no-store".to_owned(),
                body: br#"{"detail":"ressource inconnue"}"#.to_vec(),
            };
        };
        match self.image(kind, name).await {
            Some(body) => Served {
                status: 200,
                media_type: media_type(name),
                cache_control: format!("max-age={ASSETS_BROWSER_CACHE_S}"),
                body,
            },
            None => Served {
                status: 200,
                media_type: "image/gif",
                cache_control: "no-store".to_owned(),
                body: PLACEHOLDER.to_vec(),
            },
        }
    }

    /// L'image `name` de la sorte `kind` ; `None` si le nom est refusé ou l'image introuvable.
    pub(crate) async fn image(&self, kind: Kind, name: &str) -> Option<Vec<u8>> {
        if !kind.accepts(name) {
            return None;
        }
        let version = if kind.versioned() {
            self.version().await?
        } else {
            String::new()
        };
        let mut relative = PathBuf::from(kind.slug());
        if kind.versioned() {
            relative.push(&version);
        }
        relative.extend(name.split('/'));
        let url = format!("{}/cdn/{}", self.base, kind.cdn_path(&version, name));
        self.file(&relative, &url).await
    }

    /// Tous les champions de Data Dragon en français (`champion.json`) ; `None` sans version, sans
    /// fichier ni réseau, ou si le fichier est illisible. Lus une fois par version.
    pub(crate) async fn champions(&self) -> Option<Arc<Vec<DdragonChampion>>> {
        let version = self.version().await?;
        if let Some((known, champions)) = &*self
            .champions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            && *known == version
        {
            return Some(Arc::clone(champions));
        }
        let relative = format!("{version}/data/{DDRAGON_LOCALE}/champion.json");
        let url = format!("{}/cdn/{relative}", self.base);
        let raw = self.file(Path::new(&relative), &url).await?;
        let champions = Arc::new(parse_champions(&raw)?);
        *self
            .champions
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some((version, Arc::clone(&champions)));
        Some(champions)
    }

    /// Les cinq arbres de runes en français (`runesReforged.json`), tels que Data Dragon les donne ;
    /// `None` sans version, sans fichier ni réseau, ou si le fichier n'est pas une liste. Lus une fois
    /// par version.
    pub(crate) async fn rune_styles(&self) -> Option<Arc<Vec<serde_json::Value>>> {
        let version = self.version().await?;
        if let Some((known, styles)) = &*self.runes.lock().unwrap_or_else(PoisonError::into_inner)
            && *known == version
        {
            return Some(Arc::clone(styles));
        }
        let relative = format!("{version}/data/{DDRAGON_LOCALE}/runesReforged.json");
        let url = format!("{}/cdn/{relative}", self.base);
        let raw = self.file(Path::new(&relative), &url).await?;
        let styles = Arc::new(serde_json::from_slice::<Vec<serde_json::Value>>(&raw).ok()?);
        *self.runes.lock().unwrap_or_else(PoisonError::into_inner) =
            Some((version, Arc::clone(&styles)));
        Some(styles)
    }

    /// Les objets en français (`item.json`) ; `None` sans version, sans fichier ni réseau, ou si le
    /// fichier est illisible. Lus une fois par version.
    pub(crate) async fn items(&self) -> Option<Arc<Items>> {
        let version = self.version().await?;
        if let Some((known, items)) = &*self.items.lock().unwrap_or_else(PoisonError::into_inner)
            && *known == version
        {
            return Some(Arc::clone(items));
        }
        let relative = format!("{version}/data/{DDRAGON_LOCALE}/item.json");
        let url = format!("{}/cdn/{relative}", self.base);
        let raw = self.file(Path::new(&relative), &url).await?;
        let items = Arc::new(parse_items(&raw)?);
        *self.items.lock().unwrap_or_else(PoisonError::into_inner) =
            Some((version, Arc::clone(&items)));
        Some(items)
    }

    /// Version à servir : la plus récente de `versions.json`, gardée `ASSETS_VERSIONS_TTL_S`.
    async fn version(&self) -> Option<String> {
        let cached = self.dir.join(VERSIONS_FILE);
        if let Ok(meta) = tokio::fs::metadata(&cached).await {
            let age = meta
                .modified()
                .ok()
                .and_then(|modified| SystemTime::now().duration_since(modified).ok());
            if age.is_some_and(|age| age.as_secs_f64() < ASSETS_VERSIONS_TTL_S)
                && let Ok(raw) = tokio::fs::read(&cached).await
            {
                return first_version(&raw);
            }
        }
        let url = format!("{}/api/versions.json", self.base);
        let raw = match self.download(&url, &cached).await {
            Some(raw) => raw,
            // Hors ligne : une liste périmée vaut mieux que rien.
            None => tokio::fs::read(&cached).await.ok()?,
        };
        first_version(&raw)
    }

    /// Le fichier du cache, sinon téléchargé.
    async fn file(&self, relative: &Path, url: &str) -> Option<Vec<u8>> {
        let target = self.dir.join(relative);
        match tokio::fs::read(&target).await {
            Ok(data) => Some(data),
            Err(_) => self.download(url, &target).await,
        }
    }

    /// Télécharge `url` dans `target` (écriture atomique) ; un échec n'est pas retenté tout de suite.
    async fn download(&self, url: &str, target: &Path) -> Option<Vec<u8>> {
        {
            let failed = self.failed.lock().unwrap_or_else(PoisonError::into_inner);
            if failed.get(url).is_some_and(|until| *until > Instant::now()) {
                return None;
            }
        }
        let Some(data) = self.fetch(url).await.filter(|data| !data.is_empty()) else {
            let until = Instant::now() + self.retry;
            let mut failed = self.failed.lock().unwrap_or_else(PoisonError::into_inner);
            failed.insert(url.to_owned(), until);
            return None;
        };
        // Disque plein ou en lecture seule : la donnée reste servie cette fois-ci.
        if let Err(error) = self.write(target, &data).await {
            tracing::warn!(
                "[ALERTE] Cache d'images non écrit ({}) : {error}",
                target.display()
            );
        }
        Some(data)
    }

    /// Un GET ; seul un `200` vaut une réponse.
    async fn fetch(&self, url: &str) -> Option<Vec<u8>> {
        let response = self.client.get(url).send().await.ok()?;
        if response.status() != reqwest::StatusCode::OK {
            return None;
        }
        response.bytes().await.ok().map(|bytes| bytes.to_vec())
    }

    /// Écrit dans un fichier voisin puis le renomme : jamais d'image à moitié écrite.
    async fn write(&self, target: &Path, data: &[u8]) -> std::io::Result<()> {
        if let Some(parent) = target.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        let name = target.file_name().unwrap_or_default().to_string_lossy();
        let id = self.partials.fetch_add(1, Ordering::Relaxed);
        let partial = target.with_file_name(format!("{name}.{}.{id}.part", std::process::id()));
        tokio::fs::write(&partial, data).await?;
        let renamed = tokio::fs::rename(&partial, target).await;
        if renamed.is_err() {
            let _ = tokio::fs::remove_file(&partial).await;
        }
        renamed
    }
}

/// La première version de `versions.json`, si elle a la forme d'une version.
fn first_version(raw: &[u8]) -> Option<String> {
    let versions: Vec<serde_json::Value> = serde_json::from_slice(raw).ok()?;
    let first = versions.first()?.as_str()?;
    is_version(first).then(|| first.to_owned())
}

/// `{key, id, name}` de chaque entrée de `data` ; `None` si le fichier n'a pas la forme de Data Dragon.
fn parse_champions(raw: &[u8]) -> Option<Vec<DdragonChampion>> {
    let file: serde_json::Value = serde_json::from_slice(raw).ok()?;
    let mut champions = Vec::new();
    for champion in file.get("data")?.as_object()?.values() {
        champions.push((
            champion.get("key")?.as_str()?.parse().ok()?,
            champion.get("id")?.as_str()?.to_owned(),
            champion.get("name")?.as_str()?.to_owned(),
        ));
    }
    Some(champions)
}

/// Les objets de `data` ; `None` si le fichier n'a pas la forme de Data Dragon. Un objet illisible est
/// passé, les autres restent (`Assets.items`).
fn parse_items(raw: &[u8]) -> Option<Items> {
    let file: serde_json::Value = serde_json::from_slice(raw).ok()?;
    let items = file
        .get("data")?
        .as_object()?
        .iter()
        .filter_map(|(key, item)| {
            let parts = item
                .get("from")
                .and_then(serde_json::Value::as_array)
                .map_or_else(
                    || Some(Vec::new()),
                    |parts| {
                        parts
                            .iter()
                            .map(|part| part.as_str()?.parse().ok())
                            .collect::<Option<Vec<i64>>>()
                    },
                )?;
            let info = ItemInfo {
                name: item
                    .get("name")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or(key)
                    .to_owned(),
                base: item
                    .pointer("/gold/base")
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or(0),
                parts,
            };
            Some((key.parse().ok()?, info))
        });
    Some(items.collect())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::Arc;

    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::net::TcpListener;

    use super::*;

    /// Serveur local : `(chemin, code, contenu)` ; un chemin absent répond 404. Rend son adresse et le
    /// journal des chemins demandés.
    async fn server(
        routes: Vec<(&'static str, u16, &'static [u8])>,
    ) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let hits = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&hits);
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    return;
                };
                let mut buffer = [0_u8; 2048];
                let read = stream.read(&mut buffer).await.unwrap_or(0);
                let request = String::from_utf8_lossy(&buffer[..read]).into_owned();
                let path = request.split_whitespace().nth(1).unwrap_or("").to_owned();
                log.lock().unwrap().push(path.clone());
                let (status, body) = routes
                    .iter()
                    .find(|(known, _, _)| *known == path)
                    .map_or((404, &b""[..]), |(_, status, body)| (*status, *body));
                let head = format!(
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes()).await;
                let _ = stream.write_all(body).await;
                let _ = stream.shutdown().await;
            }
        });
        (base, hits)
    }

    fn hits_of(hits: &Mutex<Vec<String>>, path: &str) -> usize {
        hits.lock()
            .unwrap()
            .iter()
            .filter(|hit| *hit == path)
            .count()
    }

    const AHRI: &[u8] = b"\x89PNG-ahri";

    fn routes() -> Vec<(&'static str, u16, &'static [u8])> {
        vec![
            ("/api/versions.json", 200, br#"["16.24.1","16.23.1"]"#),
            ("/cdn/16.24.1/img/champion/Ahri.png", 200, AHRI),
            ("/cdn/img/champion/splash/Ahri_0.jpg", 200, b"jpeg"),
        ]
    }

    #[tokio::test]
    async fn un_nom_refuse_n_atteint_ni_le_reseau_ni_le_disque() {
        let dir = tempfile::tempdir().unwrap();
        let (base, hits) = server(routes()).await;
        let assets = Assets::new(dir.path().join("cache"), &base).unwrap();
        for path in [
            "/champion/../Ahri.png",
            "/champion/..%2FAhri.png",
            "/champion/Ahri.gif",
            "/champion/sous/Ahri.png",
            "/perk/../../secret.png",
            "/inconnue/Ahri.png",
            "/champion",
            "",
        ] {
            let served = assets.serve(path).await;
            assert_eq!(served.status, 404, "{path}");
            assert_eq!(served.cache_control, "no-store");
        }
        assert!(hits.lock().unwrap().is_empty());
        assert!(!dir.path().join("cache").exists());
    }

    #[tokio::test]
    async fn l_image_est_telechargee_une_fois_puis_relue_sans_reseau() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("cache");
        let (base, hits) = server(routes()).await;
        let assets = Assets::new(cache.clone(), &base).unwrap();
        let served = assets.serve("/champion/Ahri.png").await;
        assert_eq!(
            (served.status, served.media_type, served.body.as_slice()),
            (200, "image/png", AHRI)
        );
        assert_eq!(
            served.cache_control,
            format!("max-age={ASSETS_BROWSER_CACHE_S}")
        );
        assert_eq!(
            std::fs::read(cache.join("champion/16.24.1/Ahri.png")).unwrap(),
            AHRI
        );
        let leftovers = std::fs::read_dir(cache.join("champion/16.24.1"))
            .unwrap()
            .count();
        assert_eq!(leftovers, 1, "aucun .part ne reste");

        // Une autre instance, sans aucun serveur : le disque seul répond.
        let offline = Assets::new(cache.clone(), "http://127.0.0.1:1").unwrap();
        let again = offline.serve("/champion/Ahri.png").await;
        assert_eq!(again.body, AHRI);
        assert_eq!(hits_of(&hits, "/cdn/16.24.1/img/champion/Ahri.png"), 1);

        // Une sorte sans version a son propre dossier.
        let splash = assets.serve("/splash/Ahri_0.jpg").await;
        assert_eq!(
            (splash.media_type, splash.body.as_slice()),
            ("image/jpeg", &b"jpeg"[..])
        );
        assert!(cache.join("splash/Ahri_0.jpg").is_file());
    }

    #[tokio::test]
    async fn un_echec_rend_le_gif_neutre_et_n_est_retente_qu_apres_le_delai() {
        let dir = tempfile::tempdir().unwrap();
        let (base, hits) = server(routes()).await;
        let mut assets = Assets::new(dir.path().join("cache"), &base).unwrap();
        assets.retry = Duration::from_millis(300);
        let missing = "/cdn/16.24.1/img/champion/Zed.png";
        for _ in 0..2 {
            let served = assets.serve("/champion/Zed.png").await;
            assert_eq!(
                (
                    served.status,
                    served.media_type,
                    served.cache_control.as_str()
                ),
                (200, "image/gif", "no-store")
            );
            assert_eq!(served.body, PLACEHOLDER);
        }
        assert_eq!(hits_of(&hits, missing), 1);
        tokio::time::sleep(Duration::from_millis(400)).await;
        assets.serve("/champion/Zed.png").await;
        assert_eq!(hits_of(&hits, missing), 2);
    }

    #[tokio::test]
    async fn sans_version_lisible_une_sorte_versionnee_rend_le_gif_neutre() {
        let dir = tempfile::tempdir().unwrap();
        let (base, _) = server(vec![("/api/versions.json", 200, b"[\"../x\"]")]).await;
        let assets = Assets::new(dir.path().join("cache"), &base).unwrap();
        assert_eq!(assets.serve("/champion/Ahri.png").await.body, PLACEHOLDER);
        assert_eq!(first_version(b"[]"), None);
        assert_eq!(first_version(b"pas du json"), None);
        assert_eq!(first_version(br#"["16.24.1"]"#).as_deref(), Some("16.24.1"));
    }

    #[tokio::test]
    async fn les_champions_se_lisent_en_francais_une_fois_par_version() {
        const FILE: &[u8] = br#"{"data":{"MonkeyKing":{"key":"62","id":"MonkeyKing","name":"Wukong"},"Ahri":{"key":"103","id":"Ahri","name":"Ahri"}}}"#;
        let dir = tempfile::tempdir().unwrap();
        let (base, hits) = server(vec![
            ("/api/versions.json", 200, br#"["16.24.1"]"#),
            ("/cdn/16.24.1/data/fr_FR/champion.json", 200, FILE),
        ])
        .await;
        let assets = Assets::new(dir.path().join("cache"), &base).unwrap();
        let champions = assets.champions().await.unwrap();
        assert!(champions.contains(&(62, "MonkeyKing".to_owned(), "Wukong".to_owned())));
        assert_eq!(champions.len(), 2);
        assets.champions().await.unwrap();
        assert_eq!(hits_of(&hits, "/cdn/16.24.1/data/fr_FR/champion.json"), 1);
        // Hors ligne : le cache répond ; un fichier qui n'est pas de Data Dragon ne répond pas.
        let offline = Assets::new(dir.path().join("cache"), "http://127.0.0.1:1").unwrap();
        assert_eq!(offline.champions().await.unwrap().len(), 2);
        assert_eq!(parse_champions(br#"{"data":{"X":{"key":"x"}}}"#), None);
    }
    #[tokio::test]
    async fn les_arbres_de_runes_se_lisent_une_fois_par_version_et_hors_ligne() {
        const FILE: &[u8] = br#"[{"id":8000,"name":"Precision","slots":[]}]"#;
        let dir = tempfile::tempdir().unwrap();
        let (base, hits) = server(vec![
            ("/api/versions.json", 200, br#"["16.24.1"]"#),
            ("/cdn/16.24.1/data/fr_FR/runesReforged.json", 200, FILE),
        ])
        .await;
        let assets = Assets::new(dir.path().join("cache"), &base).unwrap();
        let styles = assets.rune_styles().await.unwrap();
        assert_eq!(styles[0]["id"], 8000);
        assets.rune_styles().await.unwrap();
        assert_eq!(
            hits_of(&hits, "/cdn/16.24.1/data/fr_FR/runesReforged.json"),
            1
        );
        let offline = Assets::new(dir.path().join("cache"), "http://127.0.0.1:1").unwrap();
        assert_eq!(offline.rune_styles().await.unwrap().len(), 1);
        // Un fichier qui n'est pas une liste ne répond pas.
        let (base, _) = server(vec![
            ("/api/versions.json", 200, br#"["16.24.1"]"#),
            ("/cdn/16.24.1/data/fr_FR/runesReforged.json", 200, b"{}"),
        ])
        .await;
        let other = Assets::new(dir.path().join("autre"), &base).unwrap();
        assert!(other.rune_styles().await.is_none());
    }

    #[tokio::test]
    async fn les_objets_se_lisent_une_fois_par_version_et_un_objet_illisible_est_passe() {
        const FILE: &[u8] = br#"{"data":{
            "3071":{"name":"Fendoir noir","gold":{"base":850,"total":3000},"from":["3133","1037"]},
            "1037":{"name":"Pioche","gold":{"base":875,"total":875}},
            "9":{"gold":{"base":10},"from":["x"]},
            "pas-un-nombre":{"name":"Intrus"}}}"#;
        let dir = tempfile::tempdir().unwrap();
        let (base, hits) = server(vec![
            ("/api/versions.json", 200, br#"["16.24.1"]"#),
            ("/cdn/16.24.1/data/fr_FR/item.json", 200, FILE),
        ])
        .await;
        let assets = Assets::new(dir.path().join("cache"), &base).unwrap();
        let items = assets.items().await.unwrap();
        assert_eq!(items.len(), 2, "{items:?}");
        let black = &items[&3071];
        assert_eq!(
            (black.name.as_str(), black.base, black.parts.as_slice()),
            ("Fendoir noir", 850, [3133, 1037].as_slice())
        );
        assert_eq!(items[&1037].parts, Vec::<i64>::new());
        assets.items().await.unwrap();
        assert_eq!(hits_of(&hits, "/cdn/16.24.1/data/fr_FR/item.json"), 1);
        // Hors ligne : le cache répond ; un fichier qui n'est pas de Data Dragon ne répond pas.
        let offline = Assets::new(dir.path().join("cache"), "http://127.0.0.1:1").unwrap();
        assert_eq!(offline.items().await.unwrap().len(), 2);
        let (base, _) = server(vec![
            ("/api/versions.json", 200, br#"["16.24.1"]"#),
            ("/cdn/16.24.1/data/fr_FR/item.json", 200, b"[]"),
        ])
        .await;
        let other = Assets::new(dir.path().join("autre"), &base).unwrap();
        assert!(other.items().await.is_none());
    }
}
