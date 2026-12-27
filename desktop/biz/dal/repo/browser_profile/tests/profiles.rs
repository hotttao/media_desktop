use std::{fs, sync::Barrier, thread};

use profile_domain::{Change, Error, ErrorKind, Phase, Profile, Proxy, Repository, Settings};
use profile_repo::SqliteProfiles;
use rusqlite::Connection;
use tempfile::tempdir;

type TestResult = Result<(), Box<dyn std::error::Error>>;
const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn direct(name: &str) -> Result<Settings, Error> {
    Settings::new(name, Proxy::Direct, &[])
}

fn reject<T>(result: Result<T, Error>, expected: ErrorKind) {
    assert_eq!(result.err().map(|e| e.kind()), Some(expected));
}

#[test]
fn duplicate_names_restart_and_retirement_keep_identity_and_files() -> TestResult {
    let root = tempdir()?;
    let path = root.path().join("desktop.sqlite3");
    let repo = SqliteProfiles::open(&path)?;
    assert!(repo.list()?.is_empty());
    reject(repo.get(A), ErrorKind::NotFound);
    reject(repo.change(A, 1, Change::Retire), ErrorKind::NotFound);
    let a = Profile::new(A, direct("same")?)?;
    let b = Profile::new(
        B,
        Settings::new("same", Proxy::Clash("node_1".into()), &["node_1".into()])?,
    )?;
    repo.insert(&b)?;
    repo.insert(&a)?;
    reject(repo.insert(&a), ErrorKind::AlreadyExists);
    drop(repo);

    let repo = SqliteProfiles::open(&path)?;
    assert_eq!(repo.list()?, [a.clone(), b.clone()]);
    assert!(!root.path().join("profiles").exists());
    let data = root.path().join("profiles").join(A);
    fs::create_dir_all(&data)?;
    let marker = data.join("marker");
    fs::write(&marker, "keep")?;
    let updated = repo.change(A, 1, Change::Replace(direct("z'last")?))?;
    assert_eq!(repo.list()?, [b.clone(), updated]);
    reject(repo.change(A, 1, Change::Retire), ErrorKind::Conflict);
    let retired = repo.change(A, 2, Change::Retire)?;
    assert_eq!((retired.phase, retired.revision), (Phase::Retired, 3));
    drop(repo);

    let repo = SqliteProfiles::open(&path)?;
    assert_eq!(repo.get(A)?, retired);
    assert_eq!(repo.list()?, [b]);
    reject(repo.insert(&a), ErrorKind::AlreadyExists);
    reject(
        repo.change(A, 3, Change::Replace(direct("back")?)),
        ErrorKind::Precondition,
    );
    assert_eq!(fs::read_to_string(marker)?, "keep");
    Ok(())
}

#[test]
fn independent_connections_racing_on_old_revision_commit_exactly_once() -> TestResult {
    let root = tempdir()?;
    let path = root.path().join("desktop.sqlite3");
    let first = SqliteProfiles::open(&path)?;
    let second = SqliteProfiles::open(&path)?;
    first.insert(&Profile::new(A, direct("A")?)?)?;
    let left = Change::Replace(direct("left")?);
    let right = Change::Replace(Settings::new(
        "right",
        Proxy::Clash("test".into()),
        &["test".into()],
    )?);
    let gate = Barrier::new(2);
    let (one, two) = thread::scope(|scope| {
        let writer = scope.spawn(|| {
            gate.wait();
            first.change(A, 1, left)
        });
        gate.wait();
        let two = second.change(A, 1, right);
        (writer.join(), two)
    });
    let winner = match (one.map_err(|_| "writer panicked")?, two) {
        (Ok(saved), Err(err)) | (Err(err), Ok(saved)) => {
            assert_eq!(err.kind(), ErrorKind::Conflict);
            saved
        }
        other => panic!("expected one successful write, got {other:?}"),
    };
    assert_eq!(winner.revision, 2);
    drop((first, second));
    assert_eq!(SqliteProfiles::open(&path)?.get(A)?, winner);
    Ok(())
}

#[test]
fn in_use_profiles_require_release_then_unbinding_before_retirement() -> TestResult {
    let root = tempdir()?;
    let path = root.path().join("desktop.sqlite3");
    let repo = SqliteProfiles::open(&path)?;
    repo.insert(&Profile::new(A, direct("A")?)?)?;
    let other = Connection::open(&path)?;
    other.execute(
        "UPDATE browser_profiles SET phase='starting', session_id=?1, revision=2",
        [B],
    )?;
    other.execute(
        "UPDATE browser_profiles SET phase='running', revision=3",
        [],
    )?;
    let running = repo.get(A)?;
    assert_eq!(running.phase, Phase::Running);
    assert_eq!(running.session_id.as_deref(), Some(B));
    reject(
        repo.change(A, 3, Change::Replace(direct("edit")?)),
        ErrorKind::Precondition,
    );
    reject(repo.change(A, 3, Change::Retire), ErrorKind::Precondition);
    other.execute(
        "INSERT INTO site_accounts (account_id,profile_id,site_key,subject_ref,revision,revoked,
                    observed_session_id,last_observation,observed_at_ms)
                   VALUES (?1,?2,'local','test',1,0,?3,'matched',1)",
        [B, A, B],
    )?;
    other.execute(
        "UPDATE browser_profiles SET phase='stopped', session_id=NULL, revision=4",
        [],
    )?;
    reject(repo.change(A, 4, Change::Retire), ErrorKind::Precondition);
    assert_eq!(repo.get(A)?.revision, 4);
    other.execute("UPDATE site_accounts SET revoked=1, revision=2", [])?;
    assert_eq!(repo.change(A, 4, Change::Retire)?.phase, Phase::Retired);
    Ok(())
}
