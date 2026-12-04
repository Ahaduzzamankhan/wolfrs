//! SQLite metadata index (WAL mode, busy timeout, foreign keys).

use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use rusqlite::Connection;

use crate::error::StoreError;

/// Schema for store layout version 1.
///
/// `blobs.refcount` is recomputed from `package_files` after every manifest
/// commit, so it can never drift when a package is re-extracted.
const SCHEMA: &str = r"
CREATE TABLE IF NOT EXISTS packages (
    name TEXT NOT NULL,
    version TEXT NOT NULL,
    sha256 TEXT NOT NULL,
    archive_path TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (name, version)
) WITHOUT ROWID;

CREATE TABLE IF NOT EXISTS package_files (
    name TEXT NOT NULL,
    version TEXT NOT NULL,
    path TEXT NOT NULL,
    blob TEXT NOT NULL,
    size INTEGER NOT NULL,
    mode INTEGER NOT NULL,
    PRIMARY KEY (name, version, path),
    FOREIGN KEY (name, version) REFERENCES packages(name, version) ON DELETE CASCADE
) WITHOUT ROWID;

CREATE TABLE IF NOT EXISTS blobs (
    digest TEXT PRIMARY KEY,
    size INTEGER NOT NULL,
    refcount INTEGER NOT NULL DEFAULT 0
) WITHOUT ROWID;

CREATE TABLE IF NOT EXISTS leases (
    lease_id TEXT PRIMARY KEY,
    created_at INTEGER NOT NULL
) WITHOUT ROWID;

CREATE TABLE IF NOT EXISTS lease_packages (
    lease_id TEXT NOT NULL,
    name TEXT NOT NULL,
    version TEXT NOT NULL,
    PRIMARY KEY (lease_id, name, version),
    FOREIGN KEY (lease_id) REFERENCES leases(lease_id) ON DELETE CASCADE
) WITHOUT ROWID;

CREATE TABLE IF NOT EXISTS store_schema (
    version INTEGER NOT NULL
);
";

/// Connection wrapper; `Mutex` keeps the store `Send + Sync` for concurrent
/// extraction from multiple tasks.
#[derive(Debug)]
pub(crate) struct Database {
    connection: Mutex<Connection>,
}

impl Database {
    pub(crate) fn open(path: &Path) -> Result<Self, StoreError> {
        let connection = Connection::open(path)?;
        connection.busy_timeout(Duration::from_secs(10))?;
        // WAL lets readers proceed during a manifest transaction; NORMAL keeps
        // commits cheap because manifests are recoverable from archives.
        connection.execute_batch(
            "PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA foreign_keys = ON;",
        )?;
        connection.execute_batch(SCHEMA)?;
        let version: i64 = connection.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM store_schema",
            [],
            |row| row.get(0),
        )?;
        if version == 0 {
            connection.execute("INSERT INTO store_schema(version) VALUES (1)", [])?;
        }
        Ok(Self {
            connection: Mutex::new(connection),
        })
    }

    /// Locks the connection, recovering from poison instead of panicking.
    pub(crate) fn lock(&self) -> MutexGuard<'_, Connection> {
        match self.connection.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}
