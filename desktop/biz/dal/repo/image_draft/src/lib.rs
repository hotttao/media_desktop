//! Separate from browser settings. The sole writer of draft revisions.
use image_draft::{Draft, Repository, Result, STALE, State};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use std::{path::Path, sync::Mutex};

const STORAGE: &str = "本机生图记录暂时不可用，请检查目录权限。";

pub struct Local(Mutex<Connection>);
impl Local {
    pub fn open(path: &Path) -> Result<Self> {
        let parent = path
            .parent()
            .ok_or(STORAGE)?
            .canonicalize()
            .map_err(|_| STORAGE)?;
        let db = Connection::open_with_flags(
            parent.join(path.file_name().ok_or(STORAGE)?),
            OpenFlags::default() | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(|_| STORAGE)?;
        Self::init(db)
    }
    fn init(db: Connection) -> Result<Self> {
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS image_drafts (
          id TEXT PRIMARY KEY, profile TEXT NOT NULL, origin TEXT UNIQUE, prompt TEXT NOT NULL,
          refs TEXT NOT NULL, revision INTEGER NOT NULL CHECK(revision>0),
          state INTEGER NOT NULL CHECK(state BETWEEN 0 AND 4),
          selected TEXT, selected_at INTEGER, delivered TEXT,
          CHECK ((state IN (2,4))=(selected IS NOT NULL)),
          CHECK (delivered IS NULL OR (origin IS NOT NULL AND state=2))
        );
        CREATE INDEX IF NOT EXISTS drafts_by_profile ON image_drafts(profile);
        CREATE UNIQUE INDEX IF NOT EXISTS one_active_draft ON image_drafts(profile)
          WHERE state IN (0,1) OR (state=2 AND origin IS NOT NULL AND delivered IS NULL);",
        )
        .map_err(|_| STORAGE)?;
        Ok(Self(Mutex::new(db)))
    }
}
impl Repository for Local {
    fn latest(&self, profile: &str) -> Result<Option<Draft>> {
        let db = self.0.lock().map_err(|_| STORAGE)?;
        let draft = db
            .query_row(
                "SELECT id, origin, prompt, refs, revision, state, selected, delivered
             FROM image_drafts WHERE profile=? ORDER BY rowid DESC LIMIT 1",
                [profile],
                |r| {
                    let state = match r.get::<_, i64>(5)? {
                        0 => State::Editing,
                        1 => State::HandedOff,
                        2 => State::Selected,
                        3 => State::Abandoned,
                        4 => State::Isolated,
                        _ => return Err(rusqlite::Error::InvalidQuery),
                    };
                    Ok(Draft {
                        id: r.get(0)?,
                        profile: profile.into(),
                        origin: r.get(1)?,
                        prompt: r.get(2)?,
                        references: r
                            .get::<_, String>(3)?
                            .split_whitespace()
                            .map(str::to_owned)
                            .collect(),
                        revision: r.get(4)?,
                        state,
                        selected: r.get(6)?,
                        delivered: r.get(7)?,
                    })
                },
            )
            .optional()
            .map_err(|_| STORAGE)?;
        if let Some(d) = &draft {
            d.validate()?;
        }
        Ok(draft)
    }
    fn insert(&self, d: &Draft) -> Result<()> {
        d.validate()?;
        if d.state != State::Editing || d.revision != 1 {
            return Err(STALE);
        }
        let db = self.0.lock().map_err(|_| STORAGE)?;
        db.execute(
            "INSERT INTO image_drafts(id,profile,origin,prompt,refs,revision,state)
             VALUES (?,?,?,?,?,1,0)",
            params![d.id, d.profile, d.origin, d.prompt, d.references.join(" ")],
        )
        .map_err(|e| {
            if e.sqlite_error_code() == Some(rusqlite::ErrorCode::ConstraintViolation) {
                STALE
            } else {
                STORAGE
            }
        })?;
        Ok(())
    }
    fn update(&self, d: &mut Draft) -> Result<()> {
        d.validate()?;
        let revision = d.revision.checked_add(1).ok_or(STALE)?;
        let state = match d.state {
            State::Editing => 0,
            State::HandedOff => 1,
            State::Selected => 2,
            State::Abandoned => 3,
            State::Isolated => 4,
        };
        let updated = self
            .0
            .lock()
            .map_err(|_| STORAGE)?
            .execute(
                "UPDATE image_drafts SET prompt=?1,refs=?2,revision=?3,state=?4,selected=?5,
         selected_at=CASE WHEN ?4 IN (2,4) THEN COALESCE(selected_at,unixepoch()) END,delivered=?6
         WHERE id=?7 AND profile=?8 AND origin IS ?9 AND revision=?10
         AND (state=0 AND origin IS NULL OR prompt=?1 AND refs=?2)
         AND ((state=0 AND ?4 IN (0,1,3)) OR (state=1 AND ?4 IN (2,3))
              OR (state=2 AND selected=?5 AND delivered IS NULL AND origin IS NOT NULL
                 AND ((?4=2 AND ?6 IS NOT NULL) OR (?4=4 AND ?6 IS NULL))))",
                params![
                    d.prompt,
                    d.references.join(" "),
                    revision,
                    state,
                    d.selected,
                    d.delivered,
                    d.id,
                    d.profile,
                    d.origin,
                    d.revision
                ],
            )
            .map_err(|_| STORAGE)?;
        if updated != 1 {
            return Err(STALE);
        }
        d.revision = revision;
        Ok(())
    }
}

#[test]
fn competing_revisions_and_operation_identity() -> Result<()> {
    let store = Local::init(Connection::open_in_memory().map_err(|_| STORAGE)?)?;
    let mut d = Draft::new(
        "id".into(),
        "A".into(),
        Some("op".into()),
        "cup".into(),
        vec!["1".into(), "2".into(), "1".into()],
    )?;
    store.insert(&d)?;
    let mut second = d.clone();
    second.id = "id2".into();
    second.origin = None;
    assert!(store.insert(&second).is_err());
    assert_eq!(store.latest("A")?, Some(d.clone()));
    assert_eq!(store.latest("B")?, None);
    d.handoff()?;
    store.update(&mut d)?;
    let mut stale = d.clone();
    stale.abandon()?;
    d.select("result".into())?;
    store.update(&mut d)?;
    assert!(store.update(&mut stale).is_err());
    assert!(store.insert(&second).is_err());
    d.delivered = Some("result_id".into());
    store.update(&mut d)?;
    second.origin = d.origin.clone();
    second.profile = "B".into();
    assert!(store.insert(&second).is_err());
    second.origin = None;
    second.profile = "A".into();
    store.insert(&second)?;
    assert_eq!(store.latest("A")?, Some(second));
    Ok(())
}

#[test]
fn isolation_preserves_selection_and_releases_only_the_local_slot() -> Result<()> {
    let repo = Local::init(Connection::open_in_memory().map_err(|_| STORAGE)?)?;
    let mut d = Draft::new(
        "id".into(),
        "A".into(),
        Some("op".into()),
        "cup".into(),
        vec![],
    )?;
    repo.insert(&d)?;
    d.handoff()?;
    repo.update(&mut d)?;
    d.select("file".into())?;
    repo.update(&mut d)?;
    let mut old = d.clone();
    d.abandon()?;
    repo.update(&mut d)?;
    assert_eq!(d.state, State::Isolated);
    assert_eq!(d.selected.as_deref(), Some("file"));
    assert_eq!(repo.latest("A")?, Some(d));
    old.delivered = Some("late".into());
    assert!(repo.update(&mut old).is_err());
    let next = Draft::new("new".into(), "A".into(), None, "another".into(), vec![])?;
    repo.insert(&next)?;
    Ok(())
}
