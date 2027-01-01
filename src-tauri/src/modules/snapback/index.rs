//! Clip index storage. Plain SQLite functions, so they can be tested without an app.
use super::origin::{self, Kind, Origin};
use crate::{error::Result, ffmpeg::MediaInfo};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipRow {
    pub id: i64,
    pub path: String,
    pub name: String,
    pub size_bytes: i64,
    pub created_ms: i64,
    pub duration_ms: Option<i64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<f64>,
    pub codec: Option<String>,
    pub audio_streams: u32,
    pub partial_hash: String,
    /// `game`, `desktop`, `browser` or `unknown`.
    pub source_kind: String,
    pub game_name: String,
    pub notes: String,
    pub rating: u8,
    pub favorite: bool,
    pub missing: bool,
    pub tags: Vec<String>,
}

/// What the scanner learned about one file.
#[derive(Debug, Clone)]
pub struct FileFacts {
    pub path: String,
    pub name: String,
    pub size_bytes: i64,
    pub modified_ms: i64,
    pub created_ms: i64,
    pub hash: String,
    pub media: Option<MediaInfo>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ClipPatch {
    pub source_kind: Option<Kind>,
    pub game_name: Option<String>,
    pub notes: Option<String>,
    pub rating: Option<u8>,
    pub favorite: Option<bool>,
    pub tags: Option<Vec<String>>,
}

const SELECT: &str = "SELECT c.id, path, c.name, size_bytes, created_ms, duration_ms, width, height, fps, codec,
    audio_streams, partial_hash, source_kind, game_name, notes, rating, favorite, missing,
    (SELECT group_concat(t.name, char(31)) FROM clip_tags ct JOIN tags t ON t.id = ct.tag_id WHERE ct.clip_id = c.id)
    FROM clips c";

fn row(r: &Row) -> rusqlite::Result<ClipRow> {
    Ok(ClipRow {
        id: r.get(0)?,
        path: r.get(1)?,
        name: r.get(2)?,
        size_bytes: r.get(3)?,
        created_ms: r.get(4)?,
        duration_ms: r.get(5)?,
        width: r.get(6)?,
        height: r.get(7)?,
        fps: r.get(8)?,
        codec: r.get(9)?,
        audio_streams: r.get(10)?,
        partial_hash: r.get(11)?,
        source_kind: r.get(12)?,
        game_name: r.get(13)?,
        notes: r.get(14)?,
        rating: r.get(15)?,
        favorite: r.get(16)?,
        missing: r.get(17)?,
        tags: r
            .get::<_, Option<String>>(18)?
            .map(|s| s.split('\u{1f}').map(str::to_string).collect())
            .unwrap_or_default(),
    })
}

pub fn list(c: &Connection) -> Result<Vec<ClipRow>> {
    let mut q = c.prepare(&format!("{SELECT} ORDER BY created_ms DESC"))?;
    let rows = q.query_map([], row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn get(c: &Connection, id: i64) -> Result<Option<ClipRow>> {
    Ok(c.query_row(&format!("{SELECT} WHERE c.id = ?1"), [id], row).optional()?)
}

/// Already indexed and untouched since, so the scanner can skip hashing and probing.
/// Clips indexed before FFmpeg was available are retried once `can_probe` is true.
pub fn is_current(c: &Connection, path: &str, size: i64, modified_ms: i64, can_probe: bool) -> Result<bool> {
    Ok(c.query_row(
        "SELECT 1 FROM clips WHERE path = ?1 AND size_bytes = ?2 AND modified_ms = ?3 AND missing = 0
         AND (duration_ms IS NOT NULL OR NOT ?4)",
        params![path, size, modified_ms, can_probe],
        |_| Ok(()),
    )
    .optional()?
    .is_some())
}

/// Insert or refresh. A file whose twin has vanished is treated as moved, keeping tags and notes.
pub fn upsert(c: &Connection, f: &FileFacts, exists: impl Fn(&str) -> bool) -> Result<i64> {
    let known: Option<i64> = c.query_row("SELECT id FROM clips WHERE path = ?1", [&f.path], |r| r.get(0)).optional()?;
    let id = match known {
        Some(id) => Some(id),
        None => {
            let mut q = c.prepare("SELECT id, path FROM clips WHERE partial_hash = ?1")?;
            let twins = q.query_map([&f.hash], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
            twins.collect::<rusqlite::Result<Vec<_>>>()?.into_iter().find(|(_, p)| !exists(p)).map(|(id, _)| id)
        }
    };
    let id = match id {
        Some(id) => id,
        None => {
            // Only a first guess. What was seen while capturing, or chosen by the user, is never guessed over.
            let o = origin::of_file(f.path.as_ref());
            c.execute(
                "INSERT INTO clips(path, name, size_bytes, modified_ms, created_ms, partial_hash, source_kind, game_name)
                 VALUES(?1, ?2, 0, 0, 0, '', ?3, ?4)",
                params![f.path, f.name, o.kind.as_str(), o.game],
            )?;
            c.last_insert_rowid()
        }
    };
    let m = f.media.as_ref();
    c.execute(
        "UPDATE clips SET path = ?2, name = ?3, size_bytes = ?4, modified_ms = ?5, created_ms = ?6, partial_hash = ?7,
         duration_ms = ?8, width = ?9, height = ?10, fps = ?11, codec = ?12, audio_streams = ?13, missing = 0 WHERE id = ?1",
        params![
            id, f.path, f.name, f.size_bytes, f.modified_ms, f.created_ms, f.hash,
            m.map(|m| m.duration_ms), m.map(|m| m.width), m.map(|m| m.height), m.map(|m| m.fps),
            m.map(|m| m.codec.as_str()), m.map_or(0, |m| m.audio_streams)
        ],
    )?;
    Ok(id)
}

/// What Holistic knows first-hand about a file it has just made.
pub fn set_origin(c: &Connection, path: &str, o: &Origin) -> Result<()> {
    c.execute("UPDATE clips SET source_kind = ?2, game_name = ?3 WHERE path = ?1", params![path, o.kind.as_str(), o.game])?;
    Ok(())
}

/// Guess for clips indexed before there were origins.
pub fn guess_origins(c: &Connection) -> Result<()> {
    let mut q = c.prepare("SELECT path FROM clips WHERE source_kind = 'unknown' AND game_name = ''")?;
    let rows = q.query_map([], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    for path in rows {
        let o = origin::of_file(path.as_ref());
        if o.kind != Kind::Unknown {
            set_origin(c, &path, &o)?;
        }
    }
    Ok(())
}

pub fn paths(c: &Connection) -> Result<Vec<(i64, String)>> {
    let mut q = c.prepare("SELECT id, path FROM clips")?;
    let rows = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Flag vanished files. Rows are kept: the drive may just be unplugged.
pub fn mark_missing(c: &Connection, gone: &HashSet<i64>) -> Result<()> {
    let mut q = c.prepare("SELECT id, missing FROM clips")?;
    let rows = q.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, bool>(1)?)))?;
    for (id, missing) in rows.collect::<rusqlite::Result<Vec<_>>>()? {
        if gone.contains(&id) != missing {
            c.execute("UPDATE clips SET missing = ?2 WHERE id = ?1", params![id, !missing])?;
        }
    }
    Ok(())
}

pub fn mark_path_missing(c: &Connection, path: &str) -> Result<()> {
    c.execute("UPDATE clips SET missing = 1 WHERE path = ?1", [path])?;
    Ok(())
}

pub fn patch(c: &mut Connection, id: i64, p: &ClipPatch) -> Result<()> {
    let tx = c.transaction()?;
    tx.execute(
        "UPDATE clips SET game_name = coalesce(?2, game_name), notes = coalesce(?3, notes),
         rating = coalesce(?4, rating), favorite = coalesce(?5, favorite), source_kind = coalesce(?6, source_kind) WHERE id = ?1",
        params![id, p.game_name.as_deref().map(str::trim), p.notes, p.rating, p.favorite, p.source_kind.map(Kind::as_str)],
    )?;
    if let Some(tags) = &p.tags {
        tx.execute("DELETE FROM clip_tags WHERE clip_id = ?1", [id])?;
        for t in tags.iter().map(|t| t.trim()).filter(|t| !t.is_empty()) {
            tx.execute("INSERT OR IGNORE INTO tags(name) VALUES(?1)", [t])?;
            tx.execute("INSERT OR IGNORE INTO clip_tags SELECT ?1, id FROM tags WHERE name = ?2", params![id, t])?;
        }
        tx.execute("DELETE FROM tags WHERE id NOT IN (SELECT tag_id FROM clip_tags)", [])?;
    }
    Ok(tx.commit()?)
}

pub fn set_path(c: &Connection, id: i64, path: &str, name: &str) -> Result<()> {
    c.execute("UPDATE clips SET path = ?2, name = ?3, missing = 0 WHERE id = ?1", params![id, path, name])?;
    Ok(())
}

pub fn remove(c: &Connection, id: i64) -> Result<()> {
    c.execute("DELETE FROM clips WHERE id = ?1", [id])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;

    fn facts(path: &str, hash: &str) -> FileFacts {
        FileFacts {
            path: path.into(),
            name: path.into(),
            size_bytes: 10,
            modified_ms: 5,
            created_ms: 5,
            hash: hash.into(),
            media: Some(MediaInfo { duration_ms: 1000, ..Default::default() }),
        }
    }

    #[test]
    fn moved_file_keeps_its_metadata_but_copies_do_not_steal_it() {
        let db = Db::memory();
        let mut c = db.lock();
        let id = upsert(&c, &facts("old.mp4", "h1"), |_| true).unwrap();
        let p = ClipPatch { favorite: Some(true), tags: Some(vec!["ace".into(), " Ace ".into(), "".into()]), ..Default::default() };
        patch(&mut c, id, &p).unwrap();

        let copy = upsert(&c, &facts("copy.mp4", "h1"), |_| true).unwrap();
        assert_ne!(copy, id);
        remove(&c, copy).unwrap();

        assert_eq!(upsert(&c, &facts("new.mp4", "h1"), |p| p != "old.mp4").unwrap(), id);
        let clip = get(&c, id).unwrap().unwrap();
        assert_eq!((clip.path.as_str(), clip.favorite, clip.tags), ("new.mp4", true, vec!["ace".to_string()]));
    }

    #[test]
    fn origins_are_guessed_once_and_then_kept() {
        let db = Db::memory();
        let mut c = db.lock();
        let of = |c: &Connection, id| get(c, id).unwrap().map(|r| (r.source_kind, r.game_name)).unwrap();
        let path = "C:\\Medal\\Deadlock 2026-05-01.mp4";
        let id = upsert(&c, &facts(path, "h1"), |_| true).unwrap();
        assert_eq!(of(&c, id), ("game".into(), "Deadlock".into()));
        // First-hand knowledge replaces the guess, and indexing the file again does not undo it.
        set_origin(&c, path, &Origin { kind: Kind::Desktop, game: String::new() }).unwrap();
        upsert(&c, &facts(path, "h1"), |_| true).unwrap();
        assert_eq!(of(&c, id), ("desktop".into(), String::new()));
        let p: ClipPatch = serde_json::from_str(r#"{"sourceKind":"game","gameName":" Terraria "}"#).unwrap();
        patch(&mut c, id, &p).unwrap();
        guess_origins(&c).unwrap();
        assert_eq!(of(&c, id), ("game".into(), "Terraria".into()));
        c.execute("UPDATE clips SET source_kind = 'unknown', game_name = ''", []).unwrap();
        guess_origins(&c).unwrap();
        assert_eq!(of(&c, id), ("game".into(), "Deadlock".into()));
    }

    #[test]
    fn unchanged_files_are_skipped_and_edits_are_not() {
        let db = Db::memory();
        let c = db.lock();
        upsert(&c, &facts("a.mp4", "h"), |_| true).unwrap();
        assert!(is_current(&c, "A.MP4", 10, 5, true).unwrap());
        assert!(!is_current(&c, "a.mp4", 11, 5, true).unwrap());
        upsert(&c, &FileFacts { media: None, ..facts("b.mp4", "h2") }, |_| true).unwrap();
        assert!(is_current(&c, "b.mp4", 10, 5, false).unwrap());
        assert!(!is_current(&c, "b.mp4", 10, 5, true).unwrap());
    }

    #[test]
    fn missing_is_reversible_and_unused_tags_are_pruned() {
        let db = Db::memory();
        let mut c = db.lock();
        let id = upsert(&c, &facts("a.mp4", "h"), |_| true).unwrap();
        mark_missing(&c, &HashSet::from([id])).unwrap();
        assert!(list(&c).unwrap()[0].missing);
        mark_missing(&c, &HashSet::new()).unwrap();
        assert!(!list(&c).unwrap()[0].missing);
        mark_path_missing(&c, "a.mp4").unwrap();
        assert!(list(&c).unwrap()[0].missing);
        patch(&mut c, id, &ClipPatch { tags: Some(vec!["x".into()]), ..Default::default() }).unwrap();
        patch(&mut c, id, &ClipPatch { tags: Some(vec![]), ..Default::default() }).unwrap();
        assert_eq!(c.query_row("SELECT count(*) FROM tags", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }
}
