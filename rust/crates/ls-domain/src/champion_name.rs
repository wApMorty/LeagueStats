//! Normalisation des noms de champions pour les URL `LoLalytics` et `OneTricks`.
//!
//! Port exact de `src/champion_name_normalization.py`, validé par la sonde `champion_names` du
//! banc de parité (`tests/parity.rs`). `capitalize` Python met la première lettre en majuscule et
//! le reste en minuscule ; ici `to_uppercase` remplace `title` (identiques pour les noms ASCII).

/// Segment d'URL `LoLalytics` pour un nom d'affichage (cas particuliers, puis minuscules sans
/// espaces ni apostrophes).
#[must_use]
pub fn normalize_for_url(name: &str) -> String {
    let special = match name {
        "JarvanIV" => Some("jarvaniv"),
        "AurelionSol" => Some("aurelionsol"),
        "DrMundo" => Some("drmundo"),
        "Khazix" => Some("khazix"),
        "LeeSin" => Some("leesin"),
        "Kaisa" => Some("kaisa"),
        "MissFortune" => Some("missfortune"),
        "TwistedFate" => Some("twistedfate"),
        "XinZhao" => Some("xinzhao"),
        "Chogath" => Some("chogath"),
        "KogMaw" => Some("kogmaw"),
        "RekSai" => Some("reksai"),
        "TahmKench" => Some("tahmkench"),
        "Velkoz" => Some("velkoz"),
        "Belveth" => Some("belveth"),
        "KSante" => Some("ksante"),
        "MasterYi" => Some("masteryi"),
        "MonkeyKing" => Some("wukong"),
        _ => None,
    };
    if let Some(segment) = special {
        return segment.to_owned();
    }
    name.to_lowercase().replace(['\'', ' '], "")
}

/// Nom d'affichage d'un segment d'URL `LoLalytics` (inverse de `normalize_for_url`).
#[must_use]
pub fn denormalize_from_url(url_name: &str) -> String {
    let special = match url_name.to_lowercase().as_str() {
        "jarvaniv" => Some("JarvanIV"),
        "aurelionsol" => Some("AurelionSol"),
        "drmundo" => Some("DrMundo"),
        "khazix" => Some("Khazix"),
        "leesin" => Some("LeeSin"),
        "kaisa" => Some("Kaisa"),
        "missfortune" => Some("MissFortune"),
        "twistedfate" => Some("TwistedFate"),
        "xinzhao" => Some("XinZhao"),
        "chogath" => Some("Chogath"),
        "kogmaw" => Some("KogMaw"),
        "reksai" => Some("RekSai"),
        "tahmkench" => Some("TahmKench"),
        "velkoz" => Some("Velkoz"),
        "belveth" => Some("Belveth"),
        "ksante" => Some("KSante"),
        "masteryi" => Some("MasterYi"),
        "wukong" => Some("MonkeyKing"),
        _ => None,
    };
    if let Some(name) = special {
        return name.to_owned();
    }
    capitalize(url_name)
}

/// Nom de champion pour les URL OneTricks.gg : cas particuliers, puis sans espaces ni apostrophes.
#[must_use]
pub fn normalize_for_onetricks(name: &str) -> String {
    let special = match name {
        "JarvanIV" | "Jarvan IV" => Some("JarvanIV"),
        "AurelionSol" | "Aurelion Sol" => Some("AurelionSol"),
        "DrMundo" | "Dr. Mundo" => Some("DrMundo"),
        "Khazix" | "Kha'Zix" => Some("Khazix"),
        "LeeSin" | "Lee Sin" => Some("LeeSin"),
        "Kaisa" | "Kai'Sa" => Some("Kaisa"),
        "MissFortune" | "Miss Fortune" => Some("MissFortune"),
        "TwistedFate" | "Twisted Fate" => Some("TwistedFate"),
        "XinZhao" | "Xin Zhao" => Some("XinZhao"),
        "Chogath" | "Cho'Gath" => Some("Chogath"),
        "KogMaw" | "Kog'Maw" => Some("KogMaw"),
        "RekSai" | "Rek'Sai" => Some("RekSai"),
        "TahmKench" | "Tahm Kench" => Some("TahmKench"),
        "Velkoz" | "Vel'Koz" => Some("Velkoz"),
        "Belveth" | "Bel'Veth" => Some("Belveth"),
        "KSante" | "K'Sante" => Some("KSante"),
        "MasterYi" | "Master Yi" => Some("MasterYi"),
        "MonkeyKing" | "Wukong" => Some("Wukong"),
        _ => None,
    };
    if let Some(segment) = special {
        return segment.to_owned();
    }
    name.replace([' ', '\''], "")
}

/// Première lettre en majuscule, le reste en minuscules (`str.capitalize` de Python).
fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => first.to_uppercase().collect::<String>() + &chars.as_str().to_lowercase(),
    }
}
