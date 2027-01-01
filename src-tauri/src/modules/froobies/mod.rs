pub mod dedup;
mod sources;

use crate::{
    error::{AppError, Result},
    settings::Froobies as Config,
    state::{now_ms, AppState},
};
use dedup::{merge, Deal};
use reqwest::{header, StatusCode};
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use sources::{Source, SOURCES};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;

/// Even manual refreshes leave this much time between requests to one source.
const MIN_GAP_MS: i64 = 60_000;
/// Source name of the built-in offline list.
const SEED: &str = "seed";
const MAX_BACKOFF_MS: i64 = 6 * 3_600_000;

#[derive(Debug, Clone, Default, PartialEq)]
struct SourceState {
    etag: Option<String>,
    last_modified: Option<String>,
    last_success_ms: Option<i64>,
    next_allowed_ms: i64,
    failures: u32,
    last_error: Option<String>,
}

impl SourceState {
    fn succeeded(&mut self, now: i64) {
        (self.failures, self.last_error) = (0, None);
        self.last_success_ms = Some(now);
        self.next_allowed_ms = now + MIN_GAP_MS;
    }

    /// 2, 4, 8 … minutes, capped. The server's own Retry-After wins when it is longer.
    fn failed(&mut self, now: i64, error: String, retry_after_s: Option<i64>) {
        self.failures += 1;
        self.last_error = Some(error);
        let backoff = (MIN_GAP_MS << self.failures.min(10)).min(MAX_BACKOFF_MS);
        self.next_allowed_ms = now + backoff.max(retry_after_s.unwrap_or(0).saturating_mul(1000).min(24 * 3_600_000));
    }
}

/// Time until the next automatic poll. None = wait for the policy to change.
fn poll_delay(interval_min: Option<u32>, last_ms: Option<i64>, now: i64) -> Option<Duration> {
    let interval = interval_min? as i64 * 60_000;
    let due = last_ms.map_or(now, |l| l + interval);
    // A clock set backwards must not postpone polling beyond one interval.
    Some(Duration::from_millis((due - now).clamp(0, interval) as u64))
}

fn load_state(app: &AppState, id: &str) -> Result<SourceState> {
    Ok(app
        .db
        .lock()
        .query_row(
            "SELECT etag, last_modified, last_success_ms, next_allowed_ms, failures, last_error FROM froobies_state WHERE source = ?1",
            [id],
            |r| {
                Ok(SourceState {
                    etag: r.get(0)?,
                    last_modified: r.get(1)?,
                    last_success_ms: r.get(2)?,
                    next_allowed_ms: r.get(3)?,
                    failures: r.get(4)?,
                    last_error: r.get(5)?,
                })
            },
        )
        .optional()?
        .unwrap_or_default())
}

fn save_state(app: &AppState, id: &str, s: &SourceState) -> Result<()> {
    app.db.lock().execute(
        "INSERT OR REPLACE INTO froobies_state(source, etag, last_modified, last_success_ms, next_allowed_ms, failures, last_error)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![id, s.etag, s.last_modified, s.last_success_ms, s.next_allowed_ms, s.failures, s.last_error],
    )?;
    Ok(())
}

/// Some(deals) = fresh list; None = unchanged, rate-limited or failed, so cached items stay.
async fn fetch(app: &AppState, client: &reqwest::Client, src: &Source) -> Result<Option<Vec<Deal>>> {
    let mut st = load_state(app, src.id)?;
    if now_ms() < st.next_allowed_ms {
        return Ok(None);
    }
    let mut req = client.get(src.url);
    if let Some(e) = &st.etag {
        req = req.header(header::IF_NONE_MATCH, e);
    }
    if let Some(m) = &st.last_modified {
        req = req.header(header::IF_MODIFIED_SINCE, m);
    }
    let result = async {
        let res = req.send().await.map_err(|e| (e.without_url().to_string(), None))?;
        let head = |n: header::HeaderName| res.headers().get(n).and_then(|v| v.to_str().ok()).map(str::to_string);
        if res.status() == StatusCode::NOT_MODIFIED {
            return Ok(None);
        }
        if !res.status().is_success() {
            let wait = head(header::RETRY_AFTER).and_then(|v| v.parse().ok());
            return Err((format!("HTTP {}", res.status().as_u16()), wait));
        }
        let tags = (head(header::ETAG), head(header::LAST_MODIFIED));
        let body: serde_json::Value = res.json().await.map_err(|e| (e.without_url().to_string(), None))?;
        let deals = (src.parse)(&body).ok_or_else(|| ("Unexpected response format".to_string(), None))?;
        Ok(Some((deals, tags)))
    }
    .await;
    let fresh = match result {
        Ok(None) => {
            st.succeeded(now_ms());
            None
        }
        Ok(Some((deals, tags))) => {
            (st.etag, st.last_modified) = tags;
            st.succeeded(now_ms());
            Some(deals)
        }
        Err((error, retry_after)) => {
            st.failed(now_ms(), error, retry_after);
            None
        }
    };
    save_state(app, src.id, &st)?;
    Ok(fresh)
}

/// First run without a connection: show a few games that are always free, clearly marked as built in.
/// They disappear as soon as any source answers.
fn seed_if_empty(c: &rusqlite::Connection) -> Result<()> {
    if c.query_row("SELECT EXISTS(SELECT 1 FROM froobies_items)", [], |r| r.get(0))? {
        return Ok(());
    }
    for (title, app_id) in [("Warframe", 230410), ("Dota 2", 570), ("Team Fortress 2", 440), ("Path of Exile", 238960)] {
        let deal = Deal {
            title: title.into(),
            store: "Steam".into(),
            platform: "PC".into(),
            kind: "Full Game".into(),
            url: format!("https://store.steampowered.com/app/{app_id}"),
            sources: vec![SEED.into()],
            ..Default::default()
        };
        c.execute(
            "INSERT INTO froobies_items(key, data, first_seen_ms, last_seen_ms) VALUES(?1, ?2, ?3, ?3)",
            params![dedup::key(&deal), serde_json::to_string(&deal)?, now_ms()],
        )?;
    }
    Ok(())
}

/// Combine fresh lists with cached items from sources that had nothing new.
fn combine(cached: Vec<Deal>, fresh: Vec<(&'static str, Vec<Deal>)>) -> std::collections::BTreeMap<String, Deal> {
    let updated: Vec<&str> = fresh.iter().map(|(id, _)| *id).collect();
    let kept = cached.into_iter().filter_map(|mut d| {
        d.sources.retain(|s| s != SEED && !updated.contains(&s.as_str()));
        (!d.sources.is_empty()).then_some(d)
    });
    merge(kept.chain(fresh.into_iter().flat_map(|(_, d)| d)))
}

async fn refresh(app: &AppHandle) -> Result<()> {
    let state = app.state::<AppState>();
    // One refresh at a time, whoever asked.
    let _running = state.froobies_lock.lock().await;
    let _ = app.emit("froobies://refreshing", true);
    let result = refresh_inner(&state).await;
    state.metrics.polled("froobies");
    let _ = app.emit("froobies://refreshing", false);
    let _ = app.emit("froobies://changed", ());
    result
}

async fn refresh_inner(state: &AppState) -> Result<()> {
    let client = reqwest::Client::builder()
        .user_agent(concat!("Holistic/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(20))
        .build()?;
    let cfg = state.settings().froobies;
    let mut fresh = vec![];
    for src in SOURCES.iter().filter(|s| (s.enabled)(&cfg)) {
        if let Some(deals) = fetch(state, &client, src).await? {
            fresh.push((src.id, deals));
        }
    }
    if fresh.is_empty() {
        return seed_if_empty(&state.db.lock());
    }
    let now = now_ms();
    let mut c = state.db.lock();
    let tx = c.transaction()?;
    let cached: Vec<String> = {
        let mut q = tx.prepare("SELECT data FROM froobies_items WHERE active = 1")?;
        let rows = q.query_map([], |r| r.get(0))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    let cached = cached.iter().filter_map(|s| serde_json::from_str(s).ok()).collect();
    tx.execute("UPDATE froobies_items SET active = 0", [])?;
    for (key, deal) in combine(cached, fresh) {
        // `status` is left alone, so a claimed offer stays claimed when it comes back.
        tx.execute(
            "INSERT INTO froobies_items(key, data, first_seen_ms, last_seen_ms) VALUES(?1, ?2, ?3, ?3)
             ON CONFLICT(key) DO UPDATE SET data = excluded.data, active = 1, last_seen_ms = excluded.last_seen_ms",
            params![key, serde_json::to_string(&deal)?, now],
        )?;
    }
    tx.execute("DELETE FROM froobies_items WHERE active = 0 AND last_seen_ms < ?1", [now - 180 * 86_400_000])?;
    Ok(tx.commit()?)
}

pub async fn run(app: AppHandle) {
    let state = app.state::<AppState>();
    let _w = state.metrics.worker("froobies");
    let mut policy = state.subscribe();
    let mut last = SOURCES.iter().filter_map(|s| load_state(&state, s.id).ok()?.last_success_ms).max();
    loop {
        let interval = policy.borrow_and_update().froobies_poll_minutes;
        match poll_delay(interval, last, now_ms()) {
            None => {
                if policy.changed().await.is_err() {
                    return;
                }
            }
            Some(wait) => tokio::select! {
                _ = tokio::time::sleep(wait) => {
                    let _ = refresh(&app).await;
                    last = Some(now_ms()); // also after a failure, so errors cannot cause a hot loop
                }
                r = policy.changed() => if r.is_err() { return },
            },
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    key: String,
    status: String,
    first_seen_ms: i64,
    #[serde(flatten)]
    deal: Deal,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceInfo {
    id: &'static str,
    last_success_ms: Option<i64>,
    next_allowed_ms: i64,
    error: Option<String>,
}

#[derive(Serialize)]
pub struct Feed {
    items: Vec<Item>,
    sources: Vec<SourceInfo>,
}

fn visible(d: &Deal, cfg: &Config, now: i64) -> bool {
    let on = |id: &String| id == SEED || SOURCES.iter().any(|s| s.id == id && (s.enabled)(cfg));
    d.ends_ms.is_none_or(|e| e > now) && d.sources.iter().any(on)
}

#[tauri::command(async)]
pub fn froobies_list(state: State<AppState>) -> Result<Feed> {
    state.require("froobies")?;
    let cfg = state.settings().froobies;
    let rows: Vec<(String, String, String, i64)> = {
        let c = state.db.lock();
        let mut q = c.prepare("SELECT key, data, status, first_seen_ms FROM froobies_items WHERE active = 1")?;
        let rows = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    let now = now_ms();
    let items = rows
        .into_iter()
        .filter_map(|(key, data, status, first_seen_ms)| {
            let deal: Deal = serde_json::from_str(&data).ok()?;
            visible(&deal, &cfg, now).then_some(Item { key, status, first_seen_ms, deal })
        })
        .collect();
    let sources = SOURCES
        .iter()
        .filter(|s| (s.enabled)(&cfg))
        .map(|s| {
            let st = load_state(&state, s.id)?;
            Ok(SourceInfo { id: s.id, last_success_ms: st.last_success_ms, next_allowed_ms: st.next_allowed_ms, error: st.last_error })
        })
        .collect::<Result<_>>()?;
    Ok(Feed { items, sources })
}

#[tauri::command]
pub async fn froobies_refresh(app: AppHandle) -> Result<()> {
    app.state::<AppState>().require("froobies")?;
    refresh(&app).await
}

#[tauri::command(async)]
pub fn froobies_set_status(state: State<AppState>, key: String, status: String) -> Result<()> {
    if !["new", "claimed", "dismissed"].contains(&status.as_str()) {
        return Err(AppError::msg("Unknown status"));
    }
    state.db.lock().execute("UPDATE froobies_items SET status = ?2 WHERE key = ?1", [key, status])?;
    Ok(())
}

/// Opens the stored link for an item, so the UI cannot ask for arbitrary URLs.
#[tauri::command(async)]
pub fn froobies_open(app: AppHandle, state: State<AppState>, key: String) -> Result<()> {
    let data: String =
        state.db.lock().query_row("SELECT data FROM froobies_items WHERE key = ?1", [key], |r| r.get(0))?;
    let deal: Deal = serde_json::from_str(&data)?;
    if !deal.url.starts_with("https://") {
        return Err(AppError::msg("That offer has no valid link"));
    }
    app.opener().open_url(deal.url, None::<&str>).map_err(|e| AppError::msg(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_caps_and_respects_retry_after() {
        let mut s = SourceState::default();
        let mut waits = vec![];
        for _ in 0..12 {
            s.failed(0, "x".into(), None);
            waits.push(s.next_allowed_ms / 60_000);
        }
        assert_eq!(&waits[..4], [2, 4, 8, 16]);
        assert_eq!(*waits.last().unwrap(), 360);
        s.succeeded(0);
        assert_eq!((s.failures, s.next_allowed_ms, s.last_error.clone()), (0, MIN_GAP_MS, None));
        s.failed(0, "x".into(), Some(600));
        assert_eq!(s.next_allowed_ms, 600_000);
    }

    #[test]
    fn poll_timing_follows_policy() {
        let min = |m: i64| m * 60_000;
        assert_eq!(poll_delay(None, None, 0), None);
        assert_eq!(poll_delay(Some(15), None, 5), Some(Duration::ZERO));
        assert_eq!(poll_delay(Some(15), Some(0), min(5)), Some(Duration::from_secs(600)));
        assert_eq!(poll_delay(Some(60), Some(0), min(5)), Some(Duration::from_secs(3300)));
        assert_eq!(poll_delay(Some(15), Some(0), min(99)), Some(Duration::ZERO));
        assert_eq!(poll_delay(Some(15), Some(min(500)), 0), Some(Duration::from_secs(900)));
    }

    #[test]
    fn offline_seed_fills_only_an_empty_store_and_yields_to_real_offers() {
        let db = crate::db::Db::memory();
        let c = db.lock();
        let count = || c.query_row("SELECT count(*) FROM froobies_items", [], |r| r.get::<_, i64>(0)).unwrap();
        seed_if_empty(&c).unwrap();
        seed_if_empty(&c).unwrap();
        assert_eq!(count(), 4);
        let data: String = c.query_row("SELECT data FROM froobies_items LIMIT 1", [], |r| r.get(0)).unwrap();
        let seeded: Deal = serde_json::from_str(&data).unwrap();
        assert!(visible(&seeded, &Config::default(), 0));
        assert!(combine(vec![seeded], vec![("epic", vec![])]).is_empty());
    }

    #[test]
    fn unchanged_sources_keep_their_cached_items() {
        let d = |t: &str, src: &[&str]| Deal {
            title: t.into(),
            sources: src.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        };
        let cached = vec![d("Gone", &["epic"]), d("Both", &["epic", "gamerpower"]), d("Other", &["gamerpower"])];
        let out = combine(cached, vec![("epic", vec![d("New", &["epic"])])]);
        let titles: Vec<_> = out.values().map(|d| d.title.as_str()).collect();
        assert_eq!(titles, ["Both", "New", "Other"]);
        assert_eq!(out.values().next().unwrap().sources, ["gamerpower"]);
    }
}
