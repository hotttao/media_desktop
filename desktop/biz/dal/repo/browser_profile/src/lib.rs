//! A single connection per repository. BEGIN IMMEDIATE also serializes other
//! connections to this database before any write preconditions are read.

mod migrate;

use std::{
    path::Path,
    sync::{Mutex, MutexGuard},
    time::Duration,
};

use profile_domain::{
    Change, Dependencies, Error, ErrorKind, Extensions, Phase, Profile, Proxy, Repository,
    Shortcuts,
};
use rusqlite::{
    Connection, ErrorCode, OpenFlags, OptionalExtension, Row, Transaction, TransactionBehavior,
    params,
};

pub struct SqliteProfiles {
    connection: Mutex<Connection>,
}

impl SqliteProfiles {
    pub fn open(path: &Path) -> Result<Self, Error> {
        let db = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
        )
        .map_err(storage_error)?;
        db.busy_timeout(Duration::from_millis(500))
            .map_err(storage_error)?;
        migrate::initialize(&db)?;
        Ok(Self {
            connection: Mutex::new(db),
        })
    }

    fn lock(&self) -> Result<MutexGuard<'_, Connection>, Error> {
        self.connection.lock().map_err(|_| {
            Error::with_source(ErrorKind::Internal, "profile connection lock poisoned")
        })
    }

    fn write<T>(
        &self,
        action: impl FnOnce(&Transaction<'_>) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let mut db = self.lock()?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        let result = action(&tx)?;
        tx.commit().map_err(storage_error)?;
        Ok(result)
    }
}

impl Repository for SqliteProfiles {
    fn insert(&self, profile: &Profile) -> Result<(), Error> {
        self.write(|tx| {
            // The initial-state trigger also guards duplicate IDs. Check explicitly
            // under the write lock so classification never depends on driver text.
            let exists: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM browser_profiles WHERE profile_id = ?1)",
                [&profile.profile_id], |row| row.get(0),
            ).map_err(storage_error)?;
            if exists {
                return Err(ErrorKind::AlreadyExists.into());
            }
            let (mode, key) = proxy_columns(&profile.proxy);
            tx.execute(
                "INSERT INTO browser_profiles (profile_id, display_name, proxy_mode, node_ref, revision, phase,
                        side_panel, cookie_bridge, site_shortcuts)
                 VALUES (?1, ?2, ?3, ?4, 1, 'stopped', ?5, ?6, ?7)",
                params![profile.profile_id, profile.display_name, mode, key,
                        profile.extensions.side_panel, profile.extensions.cookie_bridge,profile.shortcuts.bits()],
            ).map_err(storage_error)?;
            Ok(())
        })
    }

    fn get(&self, id: &str) -> Result<Profile, Error> {
        let db = self.lock()?;
        read(&db, id)
    }

    fn list(&self) -> Result<Vec<Profile>, Error> {
        let db = self.lock()?;
        let mut statement = db
            .prepare(
                "SELECT profile_id, display_name, proxy_mode, node_ref, revision, phase, session_id, side_panel, cookie_bridge, site_shortcuts
             FROM browser_profiles WHERE phase <> 'retired' ORDER BY display_name, profile_id",
            )
            .map_err(storage_error)?;
        statement
            .query_map([], decode)
            .map_err(storage_error)?
            .collect::<rusqlite::Result<_>>()
            .map_err(storage_error)
    }

    fn change(&self, id: &str, expected: i64, change: Change) -> Result<Profile, Error> {
        self.write(|tx| {
            let current = read(tx, id)?;
            let active_binding = matches!(change, Change::Retire)
                && tx.query_row(
                    "SELECT EXISTS (SELECT 1 FROM site_accounts WHERE profile_id = ?1 AND revoked = 0)",
                    [id], |row| row.get(0),
                ).map_err(storage_error)?;
            let facts = Dependencies {
                active_binding,
                // When adding the local worker, check its operation journal here in this transaction.
                pending_operation: false,
            };
            let old_phase = current.phase;
            let old_session = current.session_id.clone();
            let next = current.apply(expected, change, facts)?;
            let (mode, key) = proxy_columns(&next.proxy);
            let written = tx.execute(
                "UPDATE browser_profiles SET display_name = ?1, proxy_mode = ?2, node_ref = ?3,
                        phase = ?4, session_id = ?5, revision = revision + 1,
                        side_panel = ?6, cookie_bridge = ?7, site_shortcuts = ?12
                 WHERE profile_id = ?8 AND revision = ?9 AND phase = ?10 AND session_id IS ?11",
                params![next.display_name, mode, key, phase_name(next.phase), next.session_id,
                        next.extensions.side_panel, next.extensions.cookie_bridge, id, expected, phase_name(old_phase), old_session, next.shortcuts.bits()],
            ).map_err(storage_error)?;
            if written == 0 {
                let latest = read(tx, id)?;
                latest.check_revision(expected)?;
                if latest.phase != old_phase || latest.session_id != old_session {
                    return Err(ErrorKind::Precondition.into());
                }
                return Err(Error::with_source(ErrorKind::Internal, "profile update had no effect"));
            }
            Ok(next)
        })
    }
}

fn read(db: &Connection, id: &str) -> Result<Profile, Error> {
    db.query_row(
        "SELECT profile_id, display_name, proxy_mode, node_ref, revision, phase, session_id, side_panel, cookie_bridge, site_shortcuts
         FROM browser_profiles WHERE profile_id = ?1",
        [id],
        decode,
    )
    .optional()
    .map_err(storage_error)?
    .ok_or(ErrorKind::NotFound.into())
}

fn phase_name(phase: Phase) -> &'static str {
    match phase {
        Phase::Stopped => "stopped",
        Phase::Starting => "starting",
        Phase::Running => "running",
        Phase::Stopping => "stopping",
        Phase::Uncertain => "uncertain",
        Phase::Retired => "retired",
    }
}

fn proxy_columns(proxy: &Proxy) -> (&'static str, Option<&str>) {
    match proxy {
        Proxy::Direct => ("direct", None),
        Proxy::Clash(key) => ("clash", Some(key)),
    }
}

fn decode(row: &Row<'_>) -> rusqlite::Result<Profile> {
    let mode: String = row.get(2)?;
    let proxy = match (mode.as_str(), row.get(3)?) {
        ("direct", None) => Proxy::Direct,
        ("clash", Some(key)) => Proxy::Clash(key),
        _ => return Err(malformed(2, "invalid stored proxy")),
    };
    let phase = match row.get::<_, String>(5)?.as_str() {
        "stopped" => Phase::Stopped,
        "starting" => Phase::Starting,
        "running" => Phase::Running,
        "stopping" => Phase::Stopping,
        "uncertain" => Phase::Uncertain,
        "retired" => Phase::Retired,
        _ => return Err(malformed(5, "invalid stored phase")),
    };
    Ok(Profile {
        profile_id: row.get(0)?,
        display_name: row.get(1)?,
        proxy,
        revision: row.get(4)?,
        phase,
        session_id: row.get(6)?,
        shortcuts: Shortcuts::from_bits(row.get(9)?)
            .ok_or_else(|| malformed(9, "invalid site shortcuts"))?,
        extensions: Extensions {
            side_panel: row.get(7)?,
            cookie_bridge: row.get(8)?,
        },
    })
}

fn malformed(column: usize, message: &'static str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Text, message.into())
}

fn storage_error(cause: rusqlite::Error) -> Error {
    let kind = match cause.sqlite_error_code() {
        Some(
            ErrorCode::DatabaseBusy
            | ErrorCode::DatabaseLocked
            | ErrorCode::CannotOpen
            | ErrorCode::SystemIoFailure
            | ErrorCode::DiskFull
            | ErrorCode::ReadOnly,
        ) => ErrorKind::Unavailable,
        _ => ErrorKind::Internal,
    };
    Error::with_source(kind, cause)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_connection_enforces_foreign_keys() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("desktop.sqlite3");
        let first = SqliteProfiles::open(&path)?;
        let second = SqliteProfiles::open(&path)?;
        for repo in [first, second] {
            let enabled: bool = repo
                .lock()?
                .query_row("PRAGMA foreign_keys", [], |row| row.get(0))?;
            assert!(enabled);
        }
        Ok(())
    }

    #[test]
    fn locked_database_is_retryable_with_local_diagnostics()
    -> Result<(), Box<dyn std::error::Error>> {
        use std::error::Error as _;
        let root = tempfile::tempdir()?;
        let path = root.path().join("desktop.sqlite3");
        let repo = SqliteProfiles::open(&path)?;
        repo.lock()?.busy_timeout(Duration::ZERO)?;
        let other = Connection::open(&path)?;
        other.execute_batch("BEGIN IMMEDIATE;")?;
        let result = repo.change("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", 1, Change::Retire);
        let err = result.err().ok_or("write succeeded despite lock")?;
        assert_eq!(err.kind(), ErrorKind::Unavailable);
        assert!(err.source().is_some());
        other.execute_batch("ROLLBACK;")?;
        Ok(())
    }
}
