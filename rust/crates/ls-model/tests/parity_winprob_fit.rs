//! Parité de l'entraînement du modèle de win chance (SPEC-64 §4.6, tâche 337) : sonde
//! `winprob_fit`, écrite par `scripts/parity/dump.py` depuis `crawl_parity.db`, importé ici dans
//! un `CrawlDb` en mémoire. Tolérances par cas : 1e-6 sur les coefficients, 1e-4 sur Brier et
//! écarts de calibration.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::path::PathBuf;

use ls_db::CrawlDb;
use ls_db::legacy::import_crawl;
use ls_model::winprob::model::{MODEL_INPUTS, WinModel, evaluate, fit};
use ls_model::winprob::train::{Rows, cross_validate, load};
use ls_parity::{cases, check_output};
use serde_json::json;

/// `crawl_parity.db` du dépôt, depuis le `CARGO_MANIFEST_DIR` de ce crate.
fn crawl_parity() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("..")
        .join("tests")
        .join("fixtures")
        .join("parity")
        .join("crawl_parity.db")
}

/// Images d'un plafond donné et modèles déjà ajustés dessus.
struct Split {
    train: Rows,
    validation: Rows,
    models: BTreeMap<String, WinModel>,
}

impl Split {
    fn model(&mut self, inputs: &str) -> &WinModel {
        self.models.entry(inputs.to_owned()).or_insert_with(|| {
            let mut names: Vec<&str> = MODEL_INPUTS.to_vec();
            if inputs == "gold" {
                names.push("gold");
            }
            fit(&self.train.0, &self.train.1, &names).unwrap()
        })
    }
}

#[tokio::test]
async fn parite_winprob_fit() {
    let db = CrawlDb::open_in_memory().await.unwrap();
    import_crawl(&crawl_parity(), &db).await.unwrap();

    let all = cases("winprob_fit");
    assert!(all.len() >= 12, "{} cas", all.len());
    let mut splits: BTreeMap<usize, Split> = BTreeMap::new();
    for case in &all {
        let input = &case.input;
        let max_rows = usize::try_from(input["max_rows"].as_u64().unwrap()).unwrap();
        if let Entry::Vacant(slot) = splits.entry(max_rows) {
            let (train, validation) = load(&db, 0, max_rows, None).await.unwrap();
            slot.insert(Split {
                train,
                validation,
                models: BTreeMap::new(),
            });
        }
        let split = splits.get_mut(&max_rows).unwrap();
        let actual = match input["part"].as_str().unwrap() {
            "load" => {
                let wins: i64 = split.validation.1.iter().sum();
                #[allow(clippy::cast_precision_loss)]
                let base_rate = wins as f64 / split.validation.1.len() as f64;
                json!({
                    "train_images": split.train.0.len(),
                    "validation_images": split.validation.0.len(),
                    "base_rate": base_rate,
                })
            }
            "fit" => {
                let model = split.model(input["inputs"].as_str().unwrap());
                json!({"mean": model.mean, "scale": model.scale, "weights": model.weights})
            }
            "evaluate" => {
                let model = split.model(input["inputs"].as_str().unwrap()).clone();
                let score = evaluate(&model, &split.validation.0, &split.validation.1);
                serde_json::to_value(score.unwrap()).unwrap()
            }
            "cross_validate" => {
                let score = cross_validate(&db, 5, max_rows, None).await.unwrap();
                serde_json::to_value(score.unwrap()).unwrap()
            }
            part => panic!("partie inconnue : {part}"),
        };
        if let Err(message) = check_output(case, &actual) {
            panic!("{} : {message}", case.file.display());
        }
    }
}
