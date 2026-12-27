use profile_domain::Repository;
use profile_repo::SqliteProfiles;
use rusqlite::Connection;
use tempfile::tempdir;

type TestResult = Result<(), Box<dyn std::error::Error>>;
const PROFILES: &str = include_str!("../../../../../migrations/0001_browser_profiles.sql");
const ID: &str = "0123456789abcdef0123456789abcdef";

fn version(db: &Connection) -> rusqlite::Result<i64> {
    db.query_row("PRAGMA user_version", [], |row| row.get(0))
}

#[test]
fn unversioned_tables_and_unknown_versions_are_preserved() -> TestResult {
    for unsupported in [0, 3] {
        let root = tempdir()?;
        let path = root.path().join("desktop.sqlite3");
        let db = Connection::open(&path)?;
        db.execute_batch("CREATE TABLE legacy (value); INSERT INTO legacy VALUES ('keep');")?;
        db.pragma_update(None, "user_version", unsupported)?;
        drop(db);
        assert!(SqliteProfiles::open(&path).is_err());
        let db = Connection::open(&path)?;
        assert_eq!(version(&db)?, unsupported);
        let saved: String = db.query_row("SELECT value FROM legacy", [], |row| row.get(0))?;
        assert_eq!(saved, "keep");
        assert!(!db.table_exists(None, "browser_profiles")?);
    }
    Ok(())
}

#[test]
fn failed_second_script_rolls_back_then_resumes_from_committed_first_script() -> TestResult {
    let root = tempdir()?;
    let path = root.path().join("desktop.sqlite3");
    let db = Connection::open(&path)?;
    db.execute_batch(PROFILES)?;
    assert_eq!(version(&db)?, 1);
    db.execute(
        "INSERT INTO browser_profiles (profile_id,display_name,proxy_mode,revision,phase)
                VALUES (?1,'keep','direct',1,'stopped')",
        [ID],
    )?;
    // A name collision on the last trigger fails *after* creating the new table.
    db.execute_batch(
        "CREATE TRIGGER browser_profile_require_unbound BEFORE UPDATE ON browser_profiles
                      BEGIN SELECT 1; END;",
    )?;
    drop(db);
    assert!(SqliteProfiles::open(&path).is_err());
    let db = Connection::open(&path)?;
    assert_eq!(version(&db)?, 1);
    assert!(!db.table_exists(None, "site_accounts")?);
    db.execute_batch("DROP TRIGGER browser_profile_require_unbound;")?;
    drop(db);
    for _ in 0..2 {
        let repo = SqliteProfiles::open(&path)?;
        assert_eq!(repo.get(ID)?.display_name, "keep");
        let db = Connection::open(&path)?;
        assert_eq!(version(&db)?, 2);
        assert!(db.table_exists(None, "site_accounts")?);
    }
    Ok(())
}

#[test]
fn concurrent_first_open_installs_once() -> TestResult {
    let root = tempdir()?;
    let path = root.path().join("desktop.sqlite3");
    let gate = std::sync::Barrier::new(2);
    let open = || {
        gate.wait();
        SqliteProfiles::open(&path)
    };
    let (first, second) = std::thread::scope(|scope| {
        let other = scope.spawn(open);
        (open(), other.join())
    });
    assert!(first?.list()?.is_empty());
    assert!(
        second
            .map_err(|_| "migration thread panicked")??
            .list()?
            .is_empty()
    );
    assert_eq!(version(&Connection::open(&path)?)?, 2);
    Ok(())
}
