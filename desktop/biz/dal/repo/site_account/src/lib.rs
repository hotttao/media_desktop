//! A single connection per repository. BEGIN IMMEDIATE also serializes other
//! connections to this database before any write preconditions are read.

use std::{
    path::Path,
    sync::{Mutex, MutexGuard},
    time::Duration,
};

use account_domain::{Change, Error, ErrorKind, Observation, Repository, SiteAccount};
use rusqlite::{
    Connection, ErrorCode, OpenFlags, OptionalExtension, Row, Transaction, TransactionBehavior,
    params,
};

pub struct SqliteAccounts {
    connection: Mutex<Connection>,
}

impl SqliteAccounts {
    pub fn open(path: &Path) -> Result<Self, Error> {
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)
            .map_err(storage_error)?;
        db.busy_timeout(Duration::from_millis(500))
            .map_err(storage_error)?;
        db.pragma_update(None, "foreign_keys", true)
            .map_err(storage_error)?;
        if !db
            .query_row("PRAGMA foreign_keys", [], |r| r.get::<_, bool>(0))
            .map_err(storage_error)?
        {
            return Err(ErrorKind::Internal.into());
        }
        db.prepare("SELECT account_id,profile_id,site_key,revision,revoked,observed_session_id,last_observation,observed_at_ms,subject_ref FROM site_accounts").map_err(storage_error)?;
        Ok(Self {
            connection: Mutex::new(db),
        })
    }

    fn lock(&self) -> Result<MutexGuard<'_, Connection>, Error> {
        self.connection.lock().map_err(|_| {
            Error::with_source(ErrorKind::Internal, "site account connection lock poisoned")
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

impl Repository for SqliteAccounts {
    fn running(&self, profile: &str, session: &str) -> Result<(), Error> {
        let db = self.lock()?;
        check_profile(&db, profile, Some(session))
    }

    fn get(&self, id: &str) -> Result<SiteAccount, Error> {
        self.lock()?.query_row(
            "SELECT account_id,profile_id,site_key,revision,revoked,observed_session_id,last_observation,observed_at_ms
             FROM site_accounts WHERE account_id = ?1", [id], decode)
             .optional().map_err(storage_error)?.ok_or(ErrorKind::NotFound.into())
    }

    fn list(&self, profile: &str) -> Result<Vec<SiteAccount>, Error> {
        let db = self.lock()?;
        // Profiles are never physically deleted, including after retirement.
        state(&db, profile)?;
        let mut statement = db.prepare(
            "SELECT account_id,profile_id,site_key,revision,revoked,observed_session_id,last_observation,observed_at_ms
             FROM site_accounts WHERE profile_id = ?1 AND revoked = 0 ORDER BY site_key")
             .map_err(storage_error)?;
        statement
            .query_map([profile], decode)
            .map_err(storage_error)?
            .collect::<rusqlite::Result<_>>()
            .map_err(storage_error)
    }

    fn insert(&self, account: &SiteAccount, subject: &str) -> Result<(), Error> {
        self.write(|tx| {
            check_profile(tx, &account.profile_id, Some(&account.observed_session_id))?;
            // The trigger rejects all three duplicate keys identically. Classify them
            // under this transaction before INSERT, independently of SQLite text.
            let duplicate: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM site_accounts WHERE account_id = ?1 OR
                    (revoked = 0 AND site_key = ?2 AND (profile_id = ?3 OR subject_ref = ?4)))",
                params![account.account_id,account.site_key,account.profile_id,subject], |row| row.get(0)
            ).map_err(storage_error)?;
            if duplicate {return Err(ErrorKind::AlreadyExists.into());}
            tx.execute(
                "INSERT INTO site_accounts (account_id,profile_id,site_key,subject_ref,revision,revoked,
                    observed_session_id,last_observation,observed_at_ms)
                    VALUES (?1,?2,?3,?4,1,0,?5,'matched',?6)",
                params![account.account_id,account.profile_id,account.site_key,subject,account.observed_session_id,account.observed_at_ms]
            ).map_err(storage_error)?;
            Ok(())
        })
    }

    fn change(&self, id: &str, expected: i64, change: Change) -> Result<SiteAccount, Error> {
        self.write(|tx| {
            let (current, subject) = tx.query_row(
                "SELECT account_id,profile_id,site_key,revision,revoked,observed_session_id,last_observation,observed_at_ms,subject_ref
                 FROM site_accounts WHERE account_id = ?1", [id], |row| Ok((decode(row)?, row.get::<_,String>(8)?)))
                 .optional().map_err(storage_error)?.ok_or(ErrorKind::NotFound)?;
            current.check_active(expected)?;
            let session = match &change {
                Change::Verify {session_id,..} => Some(session_id.as_str()),
                Change::Unbind => None,
            };
            check_profile(tx, &current.profile_id, session)?;
            // P3 has no site submissions. A future execution journal must be
            // checked under this same write lock before releasing a binding.
            let next = current.apply(expected, &subject, change, false)?;
            let outcome = match next.last_observation {
                Observation::Matched => "matched",
                Observation::SignedOut => "signed_out",
                Observation::Mismatch => "mismatch",
                Observation::Unknown => "unknown",
            };
            let written = tx.execute(
                "UPDATE site_accounts SET revision = revision + 1, revoked = ?1, observed_session_id = ?2,
                    last_observation = ?3, observed_at_ms = ?4
                 WHERE account_id = ?5 AND revision = ?6 AND revoked = 0",
                params![next.revoked,next.observed_session_id,outcome,next.observed_at_ms,id,expected]
            ).map_err(storage_error)?;
            if written != 1 {return Err(ErrorKind::Internal.into());}
            Ok(next)
        })
    }
}

fn state(db: &Connection, profile: &str) -> Result<(String, Option<String>), Error> {
    db.query_row(
        "SELECT phase,session_id FROM browser_profiles WHERE profile_id = ?1",
        [profile],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .optional()
    .map_err(storage_error)?
    .ok_or(ErrorKind::NotFound.into())
}

fn check_profile(db: &Connection, profile: &str, session: Option<&str>) -> Result<(), Error> {
    let (phase, current) = state(db, profile)?;
    let required = if session.is_some() {
        "running"
    } else {
        "stopped"
    };
    if phase != required || current.as_deref() != session {
        return Err(ErrorKind::Precondition.into());
    }
    Ok(())
}

fn decode(row: &Row<'_>) -> rusqlite::Result<SiteAccount> {
    let last_observation = match row.get::<_, String>(6)?.as_str() {
        "matched" => Observation::Matched,
        "signed_out" => Observation::SignedOut,
        "mismatch" => Observation::Mismatch,
        "unknown" => Observation::Unknown,
        _ => return Err(malformed(6, "invalid account observation")),
    };
    Ok(SiteAccount {
        account_id: row.get(0)?,
        profile_id: row.get(1)?,
        site_key: row.get(2)?,
        revision: row.get(3)?,
        revoked: row.get(4)?,
        observed_session_id: row.get(5)?,
        last_observation,
        observed_at_ms: row.get(7)?,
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
    use account_domain::Evidence;

    #[test]
    fn late_page_results_cannot_bind_or_refresh_an_ended_session()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("desktop.sqlite3");
        let db = Connection::open(&path)?;
        db.execute_batch(include_str!(
            "../../../../../migrations/0001_browser_profiles.sql"
        ))?;
        db.execute_batch(include_str!(
            "../../../../../migrations/0002_site_accounts.sql"
        ))?;
        db.execute_batch(include_str!(
            "../../../../../migrations/0003_profile_extensions.sql"
        ))?;
        let repo = SqliteAccounts::open(&path)?;
        let enabled: bool = repo
            .lock()?
            .query_row("PRAGMA foreign_keys", [], |row| row.get(0))?;
        assert!(enabled);
        let mut account = SiteAccount {
            account_id: "a".repeat(32),
            profile_id: "b".repeat(32),
            site_key: "doubao".into(),
            revision: 1,
            revoked: false,
            observed_session_id: "c".repeat(32),
            last_observation: Observation::Matched,
            observed_at_ms: 1,
        };
        db.execute(
            "INSERT INTO browser_profiles (profile_id, display_name, proxy_mode, revision, phase)
             VALUES (?1,'A','direct',1,'stopped')",
            [&account.profile_id],
        )?;
        db.execute(
            "UPDATE browser_profiles SET revision=2,phase='starting',session_id=?1",
            [&account.observed_session_id],
        )?;
        db.execute("UPDATE browser_profiles SET revision=3,phase='running'", [])?;
        repo.insert(&account, "subject")?;
        db.execute(
            "UPDATE browser_profiles SET revision=4,phase='stopped',session_id=NULL",
            [],
        )?;
        let change = Change::Verify {
            evidence: Evidence::SignedOut,
            session_id: account.observed_session_id.clone(),
            at_ms: 2,
        };
        let late = repo.change(&account.account_id, 1, change);
        assert!(matches!(late,Err(err) if err.kind()==ErrorKind::Precondition));
        assert_eq!(repo.get(&account.account_id)?, account);
        account.account_id = "d".repeat(32);
        account.site_key = "muse".into();
        assert!(
            matches!(repo.insert(&account,"another"),Err(err) if err.kind()==ErrorKind::Precondition)
        );
        Ok(())
    }
}
