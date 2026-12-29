use profile_domain::{Extensions, Phase, Repository};
use profile_repo::SqliteProfiles;
use rusqlite::Connection;
use tempfile::tempdir;

type TestResult = Result<(), Box<dyn std::error::Error>>;
const PROFILES: &str = include_str!("../../../../../migrations/0001_browser_profiles.sql");
const ACCOUNTS: &str = include_str!("../../../../../migrations/0002_site_accounts.sql");
const ID: &str = "0123456789abcdef0123456789abcdef";

fn version(db: &Connection) -> rusqlite::Result<i64> {
    db.query_row("PRAGMA user_version", [], |row| row.get(0))
}

#[test]
fn unversioned_tables_and_unknown_versions_are_preserved() -> TestResult {
    for unsupported in [0, 5] {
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
        assert_eq!(version(&db)?, 4);
        assert!(db.table_exists(None, "site_accounts")?);
    }
    Ok(())
}

#[test]
fn v2_upgrade_is_atomic_and_preserves_running_profiles_and_bindings() -> TestResult {
    let root = tempdir()?;
    let path = root.path().join("desktop.sqlite3");
    let db = Connection::open(&path)?;
    db.execute_batch(PROFILES)?;
    db.execute_batch(ACCOUNTS)?;
    db.execute(
        "INSERT INTO browser_profiles (profile_id,display_name,proxy_mode,revision,phase)
         VALUES (?1,'active','direct',1,'stopped')",
        [ID],
    )?;
    db.execute(
        "UPDATE browser_profiles SET revision=2, phase='starting', session_id=?1",
        [ID],
    )?;
    db.execute_batch("UPDATE browser_profiles SET revision=3, phase='running';")?;
    db.execute(
        "INSERT INTO site_accounts VALUES (?1,?1,'doubao','fixture',1,0,?1,'matched',1)",
        [ID],
    )?;
    db.execute_batch(
        "CREATE TRIGGER browser_profile_extensions_stopped BEFORE UPDATE ON browser_profiles
         BEGIN SELECT 1; END;",
    )?;
    assert!(SqliteProfiles::open(&path).is_err());
    assert_eq!(version(&db)?, 2);
    for column in ["side_panel", "cookie_bridge"] {
        assert!(
            db.prepare(&format!("SELECT {column} FROM browser_profiles"))
                .is_err()
        );
    }
    db.execute_batch("DROP TRIGGER browser_profile_extensions_stopped;")?;
    for _ in 0..2 {
        let repo = SqliteProfiles::open(&path)?;
        let profile = repo.get(ID)?;
        assert_eq!(version(&db)?, 4);
        assert_eq!(profile.extensions, Extensions::default());
        assert_eq!(profile.shortcuts, profile_domain::Shortcuts::default());
        assert_eq!((profile.revision, profile.phase), (3, Phase::Running));
        assert_eq!(profile.session_id.as_deref(), Some(ID));
        let bound: String = db.query_row(
            "SELECT profile_id FROM site_accounts WHERE revoked=0",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(bound, ID);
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
    assert_eq!(version(&Connection::open(&path)?)?, 4);
    Ok(())
}

#[test]
fn v3_upgrade_keeps_extension_settings_and_protects_shortcuts() -> TestResult {
    let root = tempdir()?;
    let path = root.path().join("desktop.sqlite3");
    let db = Connection::open(&path)?;
    db.execute_batch(PROFILES)?;
    db.execute_batch(ACCOUNTS)?;
    db.execute_batch(include_str!(
        "../../../../../migrations/0003_profile_extensions.sql"
    ))?;
    db.execute(
        "INSERT INTO browser_profiles (profile_id,display_name,proxy_mode,revision,phase,cookie_bridge)
         VALUES (?1,'v3','direct',1,'stopped',1)", [ID],
    )?;
    let repo = SqliteProfiles::open(&path)?;
    let profile = repo.get(ID)?;
    assert_eq!(version(&db)?, 4);
    assert!(profile.extensions.cookie_bridge);
    assert_eq!(
        profile.shortcuts.keys().collect::<Vec<_>>(),
        ["doubao", "muse", "douyin", "xiaohongshu"]
    );
    assert!(
        db.execute(
            "UPDATE browser_profiles SET revision=2,site_shortcuts=512",
            []
        )
        .is_err()
    );
    db.execute(
        "UPDATE browser_profiles SET revision=2,phase='starting',session_id=?1",
        [ID],
    )?;
    db.execute("UPDATE browser_profiles SET revision=3,phase='running'", [])?;
    assert!(
        db.execute(
            "UPDATE browser_profiles SET revision=4,site_shortcuts=0",
            []
        )
        .is_err()
    );
    assert_eq!(repo.get(ID)?.revision, 3);
    Ok(())
}
