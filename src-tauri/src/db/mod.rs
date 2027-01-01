use crate::error::Result;
use rusqlite::{params, Connection, OptionalExtension};
use std::{
    path::Path,
    sync::{Mutex, MutexGuard},
};

/// Append-only. Index + 1 is the schema version stored in `user_version`.
const MIGRATIONS: &[&str] = &[
    include_str!("migrations/001_init.sql"),
    include_str!("migrations/002_deskctrl_and_origin.sql"),
    include_str!("migrations/003_automatic_encoder.sql"),
];

pub struct Db(Mutex<Connection>);

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        Self::init(conn)
    }

    #[cfg(test)]
    pub fn memory() -> Self {
        Self::init(Connection::open_in_memory().unwrap()).unwrap()
    }

    fn init(mut conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        let have: usize = conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(have) {
            let tx = conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", (i + 1) as i64)?;
            tx.commit()?;
        }
        Ok(Self(Mutex::new(conn)))
    }

    /// Keep the guard short-lived: never hold it across file, process or network work.
    pub fn lock(&self) -> MutexGuard<'_, Connection> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .lock()
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0))
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.lock().execute(
            "INSERT INTO settings(key, value) VALUES(?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrations_run_once_and_survive_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub/holistic.db");
        Db::open(&path).unwrap().set_setting("k", "v").unwrap();
        let db = Db::open(&path).unwrap();
        assert_eq!(db.get_setting("k").unwrap().as_deref(), Some("v"));
        let v: i64 = db.lock().query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(v as usize, MIGRATIONS.len());
    }

    /// The old default only ever fitted AMD cards. Any other choice was made by hand and stays.
    #[test]
    fn the_preselected_encoder_becomes_automatic_once() {
        let upgrade = |encoder: &str| {
            let conn = Connection::open_in_memory().unwrap();
            MIGRATIONS[..2].iter().for_each(|m| conn.execute_batch(m).unwrap());
            conn.pragma_update(None, "user_version", 2).unwrap();
            let saved = format!(r#"{{"capture":{{"encoder":"{encoder}","fps":120}},"general":{{"ecoMode":true}}}}"#);
            conn.execute("INSERT INTO settings(key, value) VALUES('app', ?1), ('other', 'not json')", [saved]).unwrap();
            let s = crate::settings::Settings::load(&Db::init(conn).unwrap());
            assert!(s.capture.fps == 120 && s.general.eco_mode);
            s.capture.encoder
        };
        assert_eq!(["h264_amf", "hevc_amf", "libx264"].map(upgrade), ["auto", "hevc_amf", "libx264"]);
    }

    /// Someone updating from the first version keeps profiles, games and ratings.
    #[test]
    fn the_first_version_upgrades_without_losses() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(MIGRATIONS[0]).unwrap();
        conn.pragma_update(None, "user_version", 1).unwrap();
        conn.execute_batch(
            "INSERT INTO deck_profiles VALUES('p', 'Mine', '{}', 1);
             INSERT INTO clips(path, name, size_bytes, modified_ms, created_ms, partial_hash, game, rating)
             VALUES('a', 'a', 1, 1, 1, 'h', 'Deadlock', 4), ('b', 'b', 1, 1, 1, 'i', '', 0);",
        )
        .unwrap();
        let db = Db::init(conn).unwrap();
        let c = db.lock();
        assert_eq!(c.query_row("SELECT name FROM desk_profiles", [], |r| r.get::<_, String>(0)).unwrap(), "Mine");
        let row = |p| c.query_row("SELECT source_kind, game_name, rating FROM clips WHERE path = ?1", [p], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))).unwrap();
        assert_eq!(row("a"), ("game".into(), "Deadlock".into(), 4));
        assert_eq!(row("b"), ("unknown".into(), String::new(), 0));
    }
}
