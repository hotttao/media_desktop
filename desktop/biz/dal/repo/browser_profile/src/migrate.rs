use profile_domain::{Error, ErrorKind};
use rusqlite::{Batch, Connection, fallible_iterator::FallibleIterator};

use super::storage_error;

const PROFILES: &str = include_str!("../../../../../migrations/0001_browser_profiles.sql");
const ACCOUNTS: &str = include_str!("../../../../../migrations/0002_site_accounts.sql");
const EXTENSIONS: &str = include_str!("../../../../../migrations/0003_profile_extensions.sql");
const SHORTCUTS: &str = include_str!("../../../../../migrations/0004_site_shortcuts.sql");

pub(super) fn initialize(db: &Connection) -> Result<(), Error> {
    db.pragma_update(None, "foreign_keys", true)
        .map_err(storage_error)?;
    let enabled: bool = db
        .query_row("PRAGMA foreign_keys", [], |row| row.get(0))
        .map_err(storage_error)?;
    if !enabled {
        return Err(Error::with_source(
            ErrorKind::Internal,
            "SQLite foreign keys disabled",
        ));
    }

    let installed = version(db)?;
    if installed == 0 {
        apply(db, 0, PROFILES)?;
    }
    db.prepare("SELECT profile_id, display_name, proxy_mode, node_ref, revision, phase, session_id FROM browser_profiles")
        .map_err(storage_error)?;
    if installed < 2 {
        apply(db, 1, ACCOUNTS)?;
    }
    db.prepare("SELECT profile_id, revoked FROM site_accounts")
        .map_err(storage_error)?;
    if installed < 3 {
        apply(db, 2, EXTENSIONS)?;
    }
    db.prepare("SELECT side_panel, cookie_bridge FROM browser_profiles")
        .map_err(storage_error)?;
    if installed < 4 {
        apply(db, 3, SHORTCUTS)?;
    }
    db.prepare("SELECT site_shortcuts FROM browser_profiles")
        .map_err(storage_error)?;
    Ok(())
}

fn version(db: &Connection) -> Result<i64, Error> {
    let version: i64 = db
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(storage_error)?;
    if !(0..=4).contains(&version) {
        return Err(Error::with_source(
            ErrorKind::Internal,
            format!("unsupported database version {version}"),
        ));
    }
    Ok(version)
}

fn apply(db: &Connection, previous: i64, script: &str) -> Result<(), Error> {
    // Use the script's own BEGIN IMMEDIATE, then recheck under the write lock.
    // Another process may have finished this migration while we were waiting.
    let mut statements = Batch::new(db, script);
    let mut begin = statements
        .next()
        .map_err(storage_error)?
        .ok_or(ErrorKind::Internal)?;
    begin.execute([]).map_err(storage_error)?;
    if db.is_autocommit() {
        return Err(Error::with_source(
            ErrorKind::Internal,
            "missing migration transaction",
        ));
    }
    let current = version(db)?;
    if current > previous {
        return db.execute_batch("ROLLBACK").map_err(storage_error);
    }
    if current != previous {
        return Err(Error::with_source(
            ErrorKind::Internal,
            "unexpected migration order",
        ));
    }
    if current == 0 {
        let occupied: bool = db.query_row(
            "SELECT EXISTS (SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name NOT GLOB 'sqlite_*')",
            [], |row| row.get(0)
        ).map_err(storage_error)?;
        if occupied {
            return Err(Error::with_source(
                ErrorKind::Internal,
                "unversioned database contains tables",
            ));
        }
    }
    // Each script commits its own version. Open drops the connection on error,
    // rolling back the incomplete script while keeping earlier commits.
    while let Some(mut statement) = statements.next().map_err(storage_error)? {
        statement.execute([]).map_err(storage_error)?;
    }
    Ok(())
}
