//! Source adapters: a URL and a parser each. Fetching, caching and backoff live in `mod.rs`.
use super::dedup::Deal;
use crate::settings::Froobies;
use serde_json::Value;

pub struct Source {
    pub id: &'static str,
    pub url: &'static str,
    pub enabled: fn(&Froobies) -> bool,
    pub parse: fn(&Value) -> Option<Vec<Deal>>,
}

pub const SOURCES: &[Source] = &[
    Source {
        id: "gamerpower",
        url: "https://www.gamerpower.com/api/giveaways",
        enabled: |f| f.gamerpower,
        parse: gamerpower,
    },
    Source {
        id: "epic",
        url: "https://store-site-backend-static.ak.epicgames.com/freeGamesPromotions?locale=en-US&country=US&allowCountries=US",
        enabled: |f| f.epic,
        parse: epic,
    },
    Source {
        id: "cheapshark",
        url: "https://www.cheapshark.com/api/1.0/deals?storeID=1,7,25&sortBy=Savings&metacritic=70&pageSize=40",
        enabled: |f| f.cheapshark,
        parse: cheapshark,
    },
];

fn s(v: &Value) -> String {
    v.as_str().unwrap_or("").trim().to_string()
}

/// Only web links ever reach the UI or the browser.
fn link(v: &Value) -> Option<String> {
    Some(s(v)).filter(|u| u.starts_with("https://"))
}

fn money(v: &Value) -> f64 {
    v.as_str().map(|t| t.trim_start_matches('$')).and_then(|t| t.parse().ok()).unwrap_or(0.0)
}

fn utc_ms(text: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(text)
        .map(|d| d.timestamp_millis())
        .or_else(|_| {
            chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S").map(|d| d.and_utc().timestamp_millis())
        })
        .ok()
}

/// "Foo (Steam) Giveaway" → "Foo". The store is shown separately.
fn clean_title(title: &str) -> &str {
    let t = title.trim();
    let Some(t) = t.strip_suffix("Giveaway").map(str::trim_end).filter(|t| !t.is_empty()) else { return t };
    match t.rfind('(') {
        Some(i) if i > 0 && t.ends_with(')') => t[..i].trim_end(),
        _ => t,
    }
}

fn gamerpower(v: &Value) -> Option<Vec<Deal>> {
    // "No active giveaways" arrives as an object with a status field.
    if v["status"].as_i64() == Some(0) {
        return Some(vec![]);
    }
    let parse = |g: &Value| {
        let platforms = s(&g["platforms"]);
        let has = |t: &str| platforms.contains(t);
        Some(Deal {
            title: clean_title(&s(&g["title"])).to_string(),
            store: if has("Steam") { "Steam" } else if has("Epic") { "Epic" } else if has("GOG") { "GOG" } else { "Other" }.into(),
            platform: if has("PC") || has("Steam") || has("Epic") || has("GOG") || has("DRM-Free") || has("Itch") {
                "PC"
            } else if ["Playstation", "Xbox", "Switch"].iter().any(|t| has(t)) {
                "Console"
            } else {
                "Other"
            }
            .into(),
            kind: match g["type"].as_str()? {
                "Game" | "Early Access" => "Full Game",
                "DLC" if !s(&g["title"]).to_lowercase().contains("pack") => "DLC",
                _ => "In-Game Loot",
            }
            .into(),
            url: link(&g["open_giveaway_url"])?,
            image: link(&g["thumbnail"]).unwrap_or_default(),
            price: 0.0,
            normal_price: money(&g["worth"]),
            ends_ms: utc_ms(&s(&g["end_date"])),
            sources: vec!["gamerpower".into()],
        })
    };
    Some(v.as_array()?.iter().filter_map(parse).filter(|d| !d.title.is_empty()).collect())
}

fn epic(v: &Value) -> Option<Vec<Deal>> {
    let parse = |g: &Value| {
        // `promotionalOffers` lists running promotions; upcoming ones are a separate field.
        let offer = g["promotions"]["promotionalOffers"]
            .as_array()?
            .iter()
            .flat_map(|o| o["promotionalOffers"].as_array().into_iter().flatten())
            .find(|o| o["discountSetting"]["discountPercentage"].as_i64() == Some(0))?;
        let slug = [&g["offerMappings"], &g["catalogNs"]["mappings"]]
            .iter()
            .find_map(|m| m[0]["pageSlug"].as_str())
            .or(g["productSlug"].as_str())
            .filter(|s| s.chars().all(|c| c.is_ascii_alphanumeric() || "-_/".contains(c)));
        let images = g["keyImages"].as_array();
        let image = ["OfferImageWide", "Thumbnail"].iter().find_map(|t| {
            images?.iter().find(|i| i["type"] == *t).and_then(|i| link(&i["url"]))
        });
        Some(Deal {
            title: s(&g["title"]),
            store: "Epic".into(),
            platform: "PC".into(),
            kind: if g["offerType"] == "DLC" || g["offerType"] == "ADD_ON" { "DLC" } else { "Full Game" }.into(),
            url: match slug {
                Some(s) => format!("https://store.epicgames.com/en-US/p/{s}"),
                None => "https://store.epicgames.com/en-US/free-games".into(),
            },
            image: image.unwrap_or_default(),
            price: 0.0,
            normal_price: g["price"]["totalPrice"]["originalPrice"].as_f64().unwrap_or(0.0) / 100.0,
            ends_ms: utc_ms(&s(&offer["endDate"])),
            sources: vec!["epic".into()],
        })
    };
    let items = v["data"]["Catalog"]["searchStore"]["elements"].as_array()?;
    Some(items.iter().filter_map(parse).collect())
}

fn cheapshark(v: &Value) -> Option<Vec<Deal>> {
    let parse = |d: &Value| {
        let id = d["dealID"].as_str()?;
        Some(Deal {
            title: s(&d["title"]),
            store: match d["storeID"].as_str()? {
                "1" => "Steam",
                "7" => "GOG",
                "25" => "Epic",
                _ => "Other",
            }
            .into(),
            platform: "PC".into(),
            kind: "Full Game".into(),
            // The ID arrives already percent-encoded.
            url: format!("https://www.cheapshark.com/redirect?dealID={id}"),
            image: link(&d["thumb"]).unwrap_or_default(),
            price: money(&d["salePrice"]),
            normal_price: money(&d["normalPrice"]),
            ends_ms: None,
            sources: vec!["cheapshark".into()],
        })
    };
    Some(v.as_array()?.iter().filter_map(parse).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn gamerpower_maps_fields() {
        let d = gamerpower(&json!([
            {"title":"Foo (Steam) Giveaway","worth":"$19.99","type":"Game","platforms":"PC, Steam","open_giveaway_url":"https://x/1","thumbnail":"https://x/t.jpg","end_date":"2026-12-31 23:59:00"},
            {"title":"Bar","worth":"N/A","type":"Loot","platforms":"Xbox One","open_giveaway_url":"https://x/2","end_date":"N/A"},
            {"title":"Bad link","type":"Game","platforms":"PC","open_giveaway_url":"javascript:alert(1)"}
        ])).unwrap();
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].title, "Foo");
        assert_eq!((clean_title("Giveaway"), clean_title("A (B) C Key Giveaway")), ("Giveaway", "A (B) C Key"));
        assert_eq!((d[0].store.as_str(), d[0].kind.as_str(), d[0].normal_price), ("Steam", "Full Game", 19.99));
        assert!(d[0].ends_ms.is_some());
        assert_eq!((d[1].platform.as_str(), d[1].kind.as_str(), d[1].ends_ms), ("Console", "In-Game Loot", None));
        assert_eq!(gamerpower(&json!({"status":0})).unwrap(), vec![]);
        assert!(gamerpower(&json!({"oops":1})).is_none());
    }

    #[test]
    fn epic_keeps_only_running_free_promotions() {
        let game = |title: &str, pct: i64, field: &str| json!({"title":title,"offerType":"BASE_GAME",
            "offerMappings":[{"pageSlug":"foo-123"}],"price":{"totalPrice":{"originalPrice":1999}},
            "promotions":{field:[{"promotionalOffers":[{"endDate":"2027-01-07T16:00:00.000Z","discountSetting":{"discountPercentage":pct}}]}]}});
        let v = json!({"data":{"Catalog":{"searchStore":{"elements":[
            game("Now", 0, "promotionalOffers"), game("Sale", 50, "promotionalOffers"),
            game("Soon", 0, "upcomingPromotionalOffers"), {"title":"None","promotions":null}]}}}});
        let d = epic(&v).unwrap();
        assert_eq!(d.len(), 1);
        assert_eq!((d[0].title.as_str(), d[0].normal_price), ("Now", 19.99));
        assert_eq!(d[0].url, "https://store.epicgames.com/en-US/p/foo-123");
    }

    #[test]
    fn cheapshark_maps_stores() {
        let d = cheapshark(&json!([{"title":"A","dealID":"a%2Bb","storeID":"7","salePrice":"1.49","normalPrice":"14.99","thumb":"http://insecure"}])).unwrap();
        assert_eq!((d[0].store.as_str(), d[0].price, d[0].image.as_str()), ("GOG", 1.49, ""));
        assert!(d[0].url.ends_with("dealID=a%2Bb"));
    }
}
