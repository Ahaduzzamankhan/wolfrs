//! Local, strictly-offline per-crate resource profiles.
//!
//! `WolfPilot` remembers how much memory each crate's `rustc` process needed so
//! later builds can serialise known-heavy units. The database lives at
//! `$WOLFRS_HOME/telemetry/crate_profiles.sqlite` and is written only through
//! [`CrateProfiles::record`], which accepts a crate name and numeric metrics.
//! Nothing else — no environment variables, arguments, paths, or compiler
//! output — can be stored, so secrets cannot leak into the profile database.
//!
//! The database is local SQLite; no network client is involved.

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, params};
use wolfrs_config::ResourceProfile;

/// Name of the telemetry directory inside `$WOLFRS_HOME`.
pub const TELEMETRY_DIRECTORY: &str = "telemetry";
/// Name of the profile database file.
pub const DATABASE_FILE: &str = "crate_profiles.sqlite";
/// Peak resident set size above which a crate is considered heavy (1 GiB).
pub const HEAVY_CRATE_BYTES: u64 = 1024 * 1024 * 1024;

const SCHEMA: &str = "\
PRAGMA journal_mode=WAL;
PRAGMA busy_timeout=5000;
CREATE TABLE IF NOT EXISTS crate_profiles (
    crate_name TEXT PRIMARY KEY NOT NULL,
    peak_rss_bytes INTEGER NOT NULL,
    longest_wall_ms INTEGER NOT NULL,
    observations INTEGER NOT NULL,
    profile TEXT NOT NULL,
    updated_at_unix INTEGER NOT NULL
);";

/// One recorded crate profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrateProfile {
    /// Crate name as reported by `rustc --crate-name`.
    pub crate_name: String,
    /// Highest observed resident set size.
    pub peak_rss_bytes: u64,
    /// Longest observed compilation wall time.
    pub longest_wall_ms: u64,
    /// Number of observations folded into this row.
    pub observations: i64,
    /// Resource profile active during the latest observation.
    pub profile: String,
    /// Unix timestamp of the latest observation.
    pub updated_at_unix: i64,
}

/// Failures opening or querying the profile database.
#[derive(Debug, thiserror::Error)]
pub enum TelemetryError {
    /// The telemetry directory could not be created.
    #[error("could not create `{}`: {source}", path.display())]
    Io {
        /// Directory being created.
        path: PathBuf,
        /// Underlying I/O error.
        #[source]
        source: std::io::Error,
    },
    /// SQLite rejected an operation.
    #[error("crate profile database error: {0}")]
    Database(#[from] rusqlite::Error),
    /// The reported crate name is empty or contains non-crate characters.
    #[error("invalid crate name `{0}` for the profile database")]
    InvalidCrate(String),
}

/// A local SQLite profile database.
pub struct CrateProfiles {
    path: PathBuf,
    connection: Connection,
}

impl fmt::Debug for CrateProfiles {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CrateProfiles")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl CrateProfiles {
    /// Opens (and initializes) the database at `path`.
    pub fn open(path: impl Into<PathBuf>) -> Result<Self, TelemetryError> {
        let path = path.into();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|source| TelemetryError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        let connection = Connection::open(&path)?;
        connection.execute_batch(SCHEMA)?;
        Ok(Self { path, connection })
    }

    /// Returns the database path.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Folds one observation into the profile for `crate_name`.
    ///
    /// Only crate names matching `[A-Za-z0-9_-]+` are accepted; everything else
    /// is rejected instead of being stored.
    pub fn record(
        &self,
        crate_name: &str,
        peak_rss_bytes: u64,
        wall: Duration,
        profile: ResourceProfile,
    ) -> Result<(), TelemetryError> {
        if !is_crate_name(crate_name) {
            return Err(TelemetryError::InvalidCrate(crate_name.to_owned()));
        }
        let wall_ms = u64::try_from(wall.as_millis()).unwrap_or(u64::MAX);
        let updated = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs());
        self.connection.execute(
            "INSERT INTO crate_profiles \
                 (crate_name, peak_rss_bytes, longest_wall_ms, observations, profile, updated_at_unix) \
             VALUES (?1, ?2, ?3, 1, ?4, ?5) \
             ON CONFLICT(crate_name) DO UPDATE SET \
                 peak_rss_bytes = MAX(peak_rss_bytes, excluded.peak_rss_bytes), \
                 longest_wall_ms = MAX(longest_wall_ms, excluded.longest_wall_ms), \
                 observations = observations + 1, \
                 profile = excluded.profile, \
                 updated_at_unix = excluded.updated_at_unix",
            params![
                crate_name,
                i64::try_from(peak_rss_bytes).unwrap_or(i64::MAX),
                i64::try_from(wall_ms).unwrap_or(i64::MAX),
                profile.as_str(),
                i64::try_from(updated).unwrap_or(i64::MAX),
            ],
        )?;
        Ok(())
    }

    /// Returns every recorded profile ordered by descending peak memory.
    pub fn entries(&self) -> Result<Vec<CrateProfile>, TelemetryError> {
        let mut statement = self.connection.prepare(
            "SELECT crate_name, peak_rss_bytes, longest_wall_ms, observations, profile, updated_at_unix \
             FROM crate_profiles ORDER BY peak_rss_bytes DESC, crate_name ASC",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(CrateProfile {
                crate_name: row.get(0)?,
                peak_rss_bytes: row.get::<_, i64>(1)?.max(0) as u64,
                longest_wall_ms: row.get::<_, i64>(2)?.max(0) as u64,
                observations: row.get(3)?,
                profile: row.get(4)?,
                updated_at_unix: row.get(5)?,
            })
        })?;
        let mut profiles = Vec::new();
        for profile in rows {
            profiles.push(profile?);
        }
        Ok(profiles)
    }

    /// Counts crates whose recorded peak exceeds `threshold`.
    pub fn heavy_crates(&self, threshold: u64) -> Result<usize, TelemetryError> {
        let threshold = i64::try_from(threshold).unwrap_or(i64::MAX);
        let count: i64 = self.connection.query_row(
            "SELECT COUNT(*) FROM crate_profiles WHERE peak_rss_bytes >= ?1",
            [threshold],
            |row| row.get(0),
        )?;
        Ok(usize::try_from(count).unwrap_or(0))
    }
}

/// Returns whether `name` is a syntactically valid crate name for telemetry.
#[must_use]
pub fn is_crate_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

/// Returns the default profile database path under `$WOLFRS_HOME`.
#[must_use]
pub fn default_path() -> Option<PathBuf> {
    let home = if let Some(home) = std::env::var_os("WOLFRS_HOME") {
        PathBuf::from(home)
    } else if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))
    {
        PathBuf::from(home).join(".wolfrs")
    } else {
        return None;
    };
    Some(home.join(TELEMETRY_DIRECTORY).join(DATABASE_FILE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_accumulate_peaks_and_observations() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let database =
            CrateProfiles::open(directory.path().join("profiles.sqlite")).expect("open database");
        database
            .record(
                "serde",
                100,
                Duration::from_millis(40),
                ResourceProfile::Balanced,
            )
            .expect("record");
        database
            .record(
                "serde",
                900,
                Duration::from_millis(20),
                ResourceProfile::LowResource,
            )
            .expect("record");
        database
            .record(
                "tokio",
                500,
                Duration::from_millis(80),
                ResourceProfile::Fast,
            )
            .expect("record");
        let entries = database.entries().expect("entries");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].crate_name, "serde");
        assert_eq!(entries[0].peak_rss_bytes, 900);
        assert_eq!(entries[0].longest_wall_ms, 40);
        assert_eq!(entries[0].observations, 2);
        assert_eq!(entries[0].profile, "low-resource");
        assert_eq!(entries[1].crate_name, "tokio");
        assert_eq!(database.heavy_crates(600).expect("count"), 1);
        assert_eq!(database.heavy_crates(1_000).expect("count"), 0);
    }

    #[test]
    fn invalid_crate_names_are_rejected_before_storage() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let database =
            CrateProfiles::open(directory.path().join("profiles.sqlite")).expect("open database");
        let secret = "SECRET_TOKEN=super-secret-value";
        assert!(
            database
                .record(secret, 1, Duration::ZERO, ResourceProfile::Balanced)
                .is_err()
        );
        assert_eq!(database.entries().expect("entries").len(), 0);
        assert!(!is_crate_name("with space"));
        assert!(!is_crate_name(""));
        assert!(!is_crate_name("../escape"));
        assert!(is_crate_name("serde_json-1"));
    }

    #[test]
    fn database_file_is_created_under_the_requested_directory() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("nested").join("profiles.sqlite");
        let database = CrateProfiles::open(&path).expect("open database");
        assert_eq!(database.path(), path.as_path());
        database
            .record("app", 10, Duration::ZERO, ResourceProfile::Balanced)
            .expect("record");
        assert!(path.is_file());
    }
}
