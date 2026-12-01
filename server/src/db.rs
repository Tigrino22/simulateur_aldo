//! Base SQLite : comptes, sessions, mondes et sauvegardes.

use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use std::path::Path;
use std::sync::Mutex;

pub struct Db {
    conn: Mutex<Connection>,
}

#[derive(Clone, Debug, Serialize)]
pub struct User {
    pub id: i64,
    pub username: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct WorldRow {
    pub id: i64,
    pub owner: i64,
    pub name: String,
    pub seed: i64,
    pub size: i64,
    pub ocean: f64,
    pub climate: f64,
    pub mutation: f64,
    pub created_at: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct SnapshotRow {
    pub id: i64,
    pub world: i64,
    pub name: String,
    pub kind: String,
    pub created_at: i64,
    pub year: i64,
    pub population: i64,
    pub bytes: i64,
    pub path: String,
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

impl Db {
    pub fn open(path: &Path) -> Result<Db> {
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA foreign_keys=ON;
             CREATE TABLE IF NOT EXISTS users (
                id INTEGER PRIMARY KEY,
                username TEXT NOT NULL UNIQUE COLLATE NOCASE,
                password_hash TEXT NOT NULL,
                created_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS sessions (
                token TEXT PRIMARY KEY,
                user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                expires_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS worlds (
                id INTEGER PRIMARY KEY,
                owner INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                name TEXT NOT NULL,
                seed INTEGER NOT NULL,
                size INTEGER NOT NULL,
                ocean REAL NOT NULL,
                climate REAL NOT NULL,
                mutation REAL NOT NULL,
                created_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS snapshots (
                id INTEGER PRIMARY KEY,
                world INTEGER NOT NULL REFERENCES worlds(id) ON DELETE CASCADE,
                name TEXT NOT NULL,
                kind TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                year INTEGER NOT NULL,
                population INTEGER NOT NULL,
                bytes INTEGER NOT NULL,
                path TEXT NOT NULL
             );",
        )?;
        Ok(Db { conn: Mutex::new(conn) })
    }

    fn c(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    // --- Comptes -------------------------------------------------------------

    pub fn create_user(&self, username: &str, hash: &str) -> Result<Option<User>> {
        let c = self.c();
        let r = c.execute("INSERT INTO users (username, password_hash, created_at) VALUES (?1, ?2, ?3)", params![username, hash, now()]);
        match r {
            Ok(_) => Ok(Some(User { id: c.last_insert_rowid(), username: username.into() })),
            Err(rusqlite::Error::SqliteFailure(e, _)) if e.code == rusqlite::ErrorCode::ConstraintViolation => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub fn user_by_name(&self, username: &str) -> Result<Option<(User, String)>> {
        Ok(self
            .c()
            .query_row("SELECT id, username, password_hash FROM users WHERE username = ?1", params![username], |r| {
                Ok((User { id: r.get(0)?, username: r.get(1)? }, r.get(2)?))
            })
            .optional()?)
    }

    pub fn count_users(&self) -> Result<i64> {
        Ok(self.c().query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))?)
    }

    pub fn create_session(&self, token: &str, user: i64, ttl: i64) -> Result<()> {
        let c = self.c();
        c.execute("DELETE FROM sessions WHERE expires_at < ?1", params![now()])?;
        c.execute("INSERT INTO sessions (token, user_id, expires_at) VALUES (?1, ?2, ?3)", params![token, user, now() + ttl])?;
        Ok(())
    }

    pub fn session_user(&self, token: &str) -> Result<Option<User>> {
        Ok(self
            .c()
            .query_row(
                "SELECT u.id, u.username FROM sessions s JOIN users u ON u.id = s.user_id WHERE s.token = ?1 AND s.expires_at > ?2",
                params![token, now()],
                |r| Ok(User { id: r.get(0)?, username: r.get(1)? }),
            )
            .optional()?)
    }

    pub fn delete_session(&self, token: &str) -> Result<()> {
        self.c().execute("DELETE FROM sessions WHERE token = ?1", params![token])?;
        Ok(())
    }

    // --- Mondes --------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    pub fn create_world(&self, owner: i64, name: &str, seed: i64, size: i64, ocean: f64, climate: f64, mutation: f64) -> Result<WorldRow> {
        let c = self.c();
        let t = now();
        c.execute(
            "INSERT INTO worlds (owner, name, seed, size, ocean, climate, mutation, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![owner, name, seed, size, ocean, climate, mutation, t],
        )?;
        Ok(WorldRow { id: c.last_insert_rowid(), owner, name: name.into(), seed, size, ocean, climate, mutation, created_at: t })
    }

    fn world_from_row(r: &rusqlite::Row) -> rusqlite::Result<WorldRow> {
        Ok(WorldRow {
            id: r.get(0)?,
            owner: r.get(1)?,
            name: r.get(2)?,
            seed: r.get(3)?,
            size: r.get(4)?,
            ocean: r.get(5)?,
            climate: r.get(6)?,
            mutation: r.get(7)?,
            created_at: r.get(8)?,
        })
    }

    pub fn worlds_of(&self, owner: i64) -> Result<Vec<WorldRow>> {
        let c = self.c();
        let mut st = c.prepare("SELECT id, owner, name, seed, size, ocean, climate, mutation, created_at FROM worlds WHERE owner = ?1 ORDER BY id")?;
        let rows = st.query_map(params![owner], Self::world_from_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn all_worlds(&self) -> Result<Vec<WorldRow>> {
        let c = self.c();
        let mut st = c.prepare("SELECT id, owner, name, seed, size, ocean, climate, mutation, created_at FROM worlds ORDER BY id")?;
        let rows = st.query_map([], Self::world_from_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn world(&self, id: i64) -> Result<Option<WorldRow>> {
        Ok(self
            .c()
            .query_row("SELECT id, owner, name, seed, size, ocean, climate, mutation, created_at FROM worlds WHERE id = ?1", params![id], Self::world_from_row)
            .optional()?)
    }

    pub fn rename_world(&self, id: i64, name: &str) -> Result<()> {
        self.c().execute("UPDATE worlds SET name = ?1 WHERE id = ?2", params![name, id])?;
        Ok(())
    }

    pub fn delete_world(&self, id: i64) -> Result<()> {
        self.c().execute("DELETE FROM worlds WHERE id = ?1", params![id])?;
        Ok(())
    }

    // --- Sauvegardes ---------------------------------------------------------

    fn snap_from_row(r: &rusqlite::Row) -> rusqlite::Result<SnapshotRow> {
        Ok(SnapshotRow {
            id: r.get(0)?,
            world: r.get(1)?,
            name: r.get(2)?,
            kind: r.get(3)?,
            created_at: r.get(4)?,
            year: r.get(5)?,
            population: r.get(6)?,
            bytes: r.get(7)?,
            path: r.get(8)?,
        })
    }

    const SNAP_COLS: &'static str = "id, world, name, kind, created_at, year, population, bytes, path";

    #[allow(clippy::too_many_arguments)]
    pub fn add_snapshot(&self, world: i64, name: &str, kind: &str, year: i64, population: i64, bytes: i64, path: &str) -> Result<i64> {
        let c = self.c();
        c.execute(
            "INSERT INTO snapshots (world, name, kind, created_at, year, population, bytes, path) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![world, name, kind, now(), year, population, bytes, path],
        )?;
        Ok(c.last_insert_rowid())
    }

    /// Met à jour (ou crée) l'unique sauvegarde automatique d'un monde.
    pub fn upsert_auto(&self, world: i64, year: i64, population: i64, bytes: i64, path: &str) -> Result<()> {
        let c = self.c();
        let n = c.execute(
            "UPDATE snapshots SET created_at = ?1, year = ?2, population = ?3, bytes = ?4, path = ?5 WHERE world = ?6 AND kind = 'auto'",
            params![now(), year, population, bytes, path, world],
        )?;
        if n == 0 {
            c.execute(
                "INSERT INTO snapshots (world, name, kind, created_at, year, population, bytes, path) VALUES (?1, 'Sauvegarde automatique', 'auto', ?2, ?3, ?4, ?5, ?6)",
                params![world, now(), year, population, bytes, path],
            )?;
        }
        Ok(())
    }

    pub fn snapshots(&self, world: i64) -> Result<Vec<SnapshotRow>> {
        let c = self.c();
        let mut st = c.prepare(&format!("SELECT {} FROM snapshots WHERE world = ?1 ORDER BY created_at DESC, id DESC", Self::SNAP_COLS))?;
        let rows = st.query_map(params![world], Self::snap_from_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn snapshot(&self, id: i64) -> Result<Option<SnapshotRow>> {
        Ok(self
            .c()
            .query_row(&format!("SELECT {} FROM snapshots WHERE id = ?1", Self::SNAP_COLS), params![id], Self::snap_from_row)
            .optional()?)
    }

    pub fn delete_snapshot(&self, id: i64) -> Result<()> {
        self.c().execute("DELETE FROM snapshots WHERE id = ?1", params![id])?;
        Ok(())
    }
}
