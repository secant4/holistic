//! Turns differently worded listings of the same offer into one card.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Deal {
    pub title: String,
    /// `Steam`, `Epic`, `GOG`, `Other`.
    pub store: String,
    /// `PC` or `Console`.
    pub platform: String,
    /// `Full Game`, `DLC`, `In-Game Loot`.
    pub kind: String,
    pub url: String,
    pub image: String,
    pub price: f64,
    pub normal_price: f64,
    pub ends_ms: Option<i64>,
    pub sources: Vec<String>,
}

const NOISE: &[&str] = &["giveaway", "free", "key", "keys", "steam", "epic", "epicgames", "gog", "pc", "store", "games", "the", "edition", "standard"];

/// Lowercased words without punctuation, brackets or storefront chatter.
pub fn normalize_title(title: &str) -> String {
    let mut depth = 0;
    let text: String = title
        .chars()
        .filter(|c| match c {
            '(' | '[' => { depth += 1; false }
            ')' | ']' => { depth = (depth - 1).max(0); false }
            _ => depth == 0,
        })
        .filter(|c| !matches!(c, '\'' | '’' | '™' | '®' | '©'))
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .to_lowercase();
    let words: Vec<&str> = text.split_whitespace().collect();
    let kept: Vec<&str> = words.iter().copied().filter(|w| !NOISE.contains(w)).collect();
    // A title made only of noise words ("The Key") must still be distinguishable.
    if kept.is_empty() { words.join(" ") } else { kept.join(" ") }
}

pub fn key(d: &Deal) -> String {
    let title = match normalize_title(&d.title) {
        t if t.is_empty() => d.title.trim().to_lowercase(),
        t => t,
    };
    format!("{title}|{}|{}", d.store.to_lowercase(), d.platform.to_lowercase())
}

/// Cheapest offer wins; gaps are filled from the others.
pub fn merge(deals: impl IntoIterator<Item = Deal>) -> BTreeMap<String, Deal> {
    let mut out = BTreeMap::<String, Deal>::new();
    for d in deals {
        let k = key(&d);
        let Some(old) = out.remove(&k) else {
            out.insert(k, d);
            continue;
        };
        let (mut best, other) = if d.price < old.price { (d, old) } else { (old, d) };
        if best.image.is_empty() {
            best.image = other.image;
        }
        if best.price == other.price {
            best.ends_ms = best.ends_ms.or(other.ends_ms);
        }
        best.normal_price = best.normal_price.max(other.normal_price);
        best.sources.extend(other.sources);
        best.sources.sort();
        best.sources.dedup();
        out.insert(k, best);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deal(title: &str, store: &str, price: f64, source: &str) -> Deal {
        Deal {
            title: title.into(),
            store: store.into(),
            platform: "PC".into(),
            price,
            sources: vec![source.into()],
            ..Default::default()
        }
    }

    #[test]
    fn titles_normalise_across_sources() {
        for t in ["Dragon's Dogma™ (Steam) Giveaway", "DRAGON’S DOGMA", "Free Dragons Dogma Steam Key", "Dragon's Dogma - Standard Edition"] {
            assert_eq!(normalize_title(t), "dragons dogma", "{t}");
        }
        assert_ne!(normalize_title("Portal"), normalize_title("Portal 2"));
        assert_eq!(normalize_title("The Key"), "the key");
        assert_eq!(normalize_title("odd ) bracket"), "odd bracket");
    }

    #[test]
    fn same_game_same_store_merges_to_the_best_offer() {
        let mut free = deal("Hades (Epic Games) Giveaway", "Epic", 0.0, "gamerpower");
        free.ends_ms = Some(9);
        let mut paid = deal("Hades", "Epic", 4.99, "cheapshark");
        paid.image = "img".into();
        paid.normal_price = 24.99;
        let m = merge([paid, free]);
        assert_eq!(m.len(), 1);
        let d = m.values().next().unwrap();
        assert_eq!((d.price, d.normal_price, d.image.as_str(), d.ends_ms), (0.0, 24.99, "img", Some(9)));
        assert_eq!(d.sources, ["cheapshark", "gamerpower"]);
    }

    #[test]
    fn store_and_platform_keep_deals_apart() {
        let mut console = deal("Hades", "Epic", 0.0, "a");
        console.platform = "Console".into();
        assert_eq!(merge([deal("Hades", "Epic", 0.0, "a"), deal("Hades", "GOG", 0.0, "a"), console]).len(), 3);
    }

    #[test]
    fn symbol_only_titles_do_not_collapse() {
        assert_ne!(key(&deal("???", "Steam", 0.0, "a")), key(&deal("!!!", "Steam", 0.0, "a")));
    }
}
