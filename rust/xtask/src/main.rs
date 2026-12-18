//! Tâches de développement du workspace. `cargo xtask layers` vérifie le graphe des couches
//! (SPEC-61 §4.1) à partir de `cargo metadata` ; `cargo xtask shots` capture les écrans (SPEC-67).

mod shots;

use std::process::{Command, ExitCode};

use anyhow::{Context, Result, anyhow, bail};
use serde_json::Value;

/// Couches autorisées : pour chaque crate `ls-*` de produit, les seuls crates internes qu'il peut
/// déclarer en dépendance (normale ou dev).
const LAYERS: &[(&str, &[&str])] = &[
    ("ls-domain", &[]),
    ("ls-db", &["ls-domain"]),
    ("ls-scrape", &["ls-domain", "ls-db"]),
    ("ls-model", &["ls-domain", "ls-db"]),
    ("ls-draft", &["ls-domain", "ls-db", "ls-model"]),
    ("ls-lcu", &["ls-domain"]),
    // Boucle du Live Coach (SPEC-66).
    (
        "ls-live",
        &[
            "ls-domain",
            "ls-db",
            "ls-scrape",
            "ls-model",
            "ls-draft",
            "ls-lcu",
        ],
    ),
    ("ls-ui", &["ls-domain"]),
    // Binaire de scrape (SPEC-63 §4.7) : outil de `tools/`, nommé `ls-*` par la spec.
    (
        "ls-update",
        &["ls-domain", "ls-db", "ls-scrape", "ls-model"],
    ),
    // Entraînement du modèle de win chance (SPEC-64 §4.5).
    ("ls-train", &["ls-domain", "ls-db", "ls-model"]),
    // Live Coach en console (SPEC-66 §4.4).
    (
        "ls-coach",
        &[
            "ls-domain",
            "ls-db",
            "ls-scrape",
            "ls-model",
            "ls-draft",
            "ls-lcu",
            "ls-live",
        ],
    ),
    (
        "ls-app",
        &[
            "ls-domain",
            "ls-db",
            "ls-scrape",
            "ls-model",
            "ls-draft",
            "ls-lcu",
            "ls-live",
            "ls-ui",
        ],
    ),
];

/// Banc de parité : dépendable seulement en dev-dependency, depuis n'importe quel crate.
const PARITY: &str = "ls-parity";

/// Arête `from -> to` entre deux crates du workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Edge {
    from: String,
    to: String,
    dev: bool,
}

/// Cibles autorisées pour un crate de la table, `None` si le crate n'y figure pas.
fn allowed_targets(from: &str) -> Option<&'static [&'static str]> {
    LAYERS
        .iter()
        .find(|(name, _)| *name == from)
        .map(|(_, targets)| *targets)
}

/// Vérifie les arêtes et retourne la liste des violations, sans préfixe.
///
/// Les crates `xtask` et `tools/*` ne sont pas contrôlés en sortie, mais aucun crate ne peut
/// en dépendre.
fn check_layers(edges: &[Edge]) -> Result<(), Vec<String>> {
    let mut violations = Vec::new();
    for edge in edges {
        let (from, to) = (edge.from.as_str(), edge.to.as_str());
        if to == PARITY {
            if !edge.dev {
                violations.push(format!(
                    "arête interdite : {from} -> {to} (dev-dependency seulement)"
                ));
            }
            continue;
        }
        if allowed_targets(to).is_none() {
            violations.push(format!(
                "arête interdite : {from} -> {to} (crate non dépendable)"
            ));
            continue;
        }
        match allowed_targets(from) {
            Some(targets) if !targets.contains(&to) => {
                violations.push(format!("arête interdite : {from} -> {to}"));
            }
            None if from.starts_with("ls-") && from != PARITY => {
                violations.push(format!("crate absent de la table des couches : {from}"));
            }
            _ => {}
        }
    }
    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations)
    }
}

/// Extrait les arêtes entre crates du workspace depuis la sortie de `cargo metadata --no-deps`.
fn parse_edges(metadata: &Value) -> Result<Vec<Edge>> {
    let packages = metadata["packages"]
        .as_array()
        .context("metadata sans champ `packages`")?;
    let members: Vec<&str> = packages.iter().filter_map(|p| p["name"].as_str()).collect();
    let mut edges = Vec::new();
    for package in packages {
        let from = package["name"].as_str().context("paquet sans nom")?;
        for dep in package["dependencies"].as_array().into_iter().flatten() {
            let Some(to) = dep["name"].as_str() else {
                continue;
            };
            if members.contains(&to) {
                edges.push(Edge {
                    from: from.to_owned(),
                    to: to.to_owned(),
                    dev: dep["kind"].as_str() == Some("dev"),
                });
            }
        }
    }
    Ok(edges)
}

/// Lance `cargo metadata`, vérifie les couches et affiche le résultat.
fn layers() -> Result<()> {
    let output = Command::new("cargo")
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .output()
        .context("lancement de `cargo metadata`")?;
    if !output.status.success() {
        bail!(
            "`cargo metadata` a échoué : {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    let metadata: Value =
        serde_json::from_slice(&output.stdout).context("sortie de `cargo metadata` invalide")?;
    let edges = parse_edges(&metadata)?;
    match check_layers(&edges) {
        Ok(()) => {
            println!("[OK] couches respectées ({} arêtes internes)", edges.len());
            Ok(())
        }
        Err(violations) => {
            for violation in &violations {
                eprintln!("[ERREUR] {violation}");
            }
            bail!("{} violation(s) de couches", violations.len())
        }
    }
}

/// Route la sous-commande demandée.
fn run() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("layers") => layers(),
        Some("shots") => shots::run(&args[1..]),
        _ => Err(anyhow!(
            "usage : cargo xtask layers | cargo xtask shots [--all | --screens a,b [--python]] [--out dossier]"
        )),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("[ERREUR] {err:#}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;

    fn edge(from: &str, to: &str, dev: bool) -> Edge {
        Edge {
            from: from.to_owned(),
            to: to.to_owned(),
            dev,
        }
    }

    #[test]
    fn graphe_autorise_passe() {
        let edges = [
            edge("ls-db", "ls-domain", false),
            edge("ls-scrape", "ls-db", false),
            edge("ls-model", "ls-db", false),
            edge("ls-draft", "ls-model", false),
            edge("ls-lcu", "ls-domain", false),
            edge("ls-ui", "ls-domain", false),
            edge("ls-app", "ls-draft", false),
            edge("ls-app", "ls-ui", false),
            edge("ls-scrape", "ls-parity", true),
        ];
        assert!(check_layers(&edges).is_ok());
    }

    #[test]
    fn arete_domain_vers_db_refusee() {
        let errors = check_layers(&[edge("ls-domain", "ls-db", false)]).unwrap_err();
        assert_eq!(errors.len(), 1);
        assert!(errors[0].contains("ls-domain") && errors[0].contains("ls-db"));
    }

    #[test]
    fn parity_en_dependance_normale_refusee() {
        let errors = check_layers(&[edge("ls-app", "ls-parity", false)]).unwrap_err();
        assert_eq!(errors.len(), 1);
        assert!(errors[0].contains("ls-parity"));
    }

    #[test]
    fn parse_edges_garde_les_dependances_internes() {
        let metadata = json!({"packages": [
            {"name": "ls-db", "dependencies": [
                {"name": "ls-domain", "kind": null},
                {"name": "serde_json", "kind": null}
            ]},
            {"name": "ls-domain", "dependencies": [{"name": "ls-db", "kind": "dev"}]}
        ]});
        let edges = parse_edges(&metadata).unwrap();
        assert_eq!(
            edges,
            vec![
                edge("ls-db", "ls-domain", false),
                edge("ls-domain", "ls-db", true)
            ]
        );
    }
}
