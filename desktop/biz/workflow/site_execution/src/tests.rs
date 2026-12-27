use super::*;
use action_readiness::Cost;
use std::{
    fs::{self, File},
    path::Path,
};
use tempfile::{NamedTempFile, TempDir};

/// Every read reopens the file. Independent handles coordinate via OS locks.
/// A fault is injected immediately before the selected atomic write.
struct Disk<'a> {
    root: &'a Path,
    fail: Option<fn(&Stage) -> bool>,
}

fn storage<T>(_: T) -> Error {
    Error::Storage
}

impl<'a> Disk<'a> {
    fn open(tmp: &'a TempDir) -> Self {
        Self {
            root: tmp.path(),
            fail: None,
        }
    }

    fn lock(&self, file: &str) -> Result<File, Error> {
        let guard = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.root.join(file))
            .map_err(storage)?;
        guard.try_lock().map_err(|_| Error::Busy)?;
        Ok(guard)
    }

    fn rows(&self) -> Result<Vec<Record>, Error> {
        match File::open(self.root.join("records.json")) {
            Ok(file) => serde_json::from_reader(file).map_err(storage),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
            Err(_) => Err(Error::Storage),
        }
    }

    fn save(&self, rows: &[Record], stage: &Stage) -> Result<(), Error> {
        if self.fail.is_some_and(|should_fail| should_fail(stage)) {
            return Err(Error::Storage);
        }
        let mut file = NamedTempFile::new_in(self.root).map_err(storage)?;
        serde_json::to_writer(&mut file, rows).map_err(storage)?;
        file.as_file().sync_all().map_err(storage)?;
        file.persist(self.root.join("records.json"))
            .map_err(storage)?;
        Ok(())
    }
}

impl Journal for Disk<'_> {
    type Slot = File;
    fn acquire(&self, profile: &str) -> Result<File, Error> {
        if !profile.bytes().all(|c| c.is_ascii_alphanumeric()) {
            return Err(Error::Conflict);
        }
        self.lock(&format!("profile-{profile}.lock"))
    }

    fn read(&self, key: &Key) -> Result<Option<Record>, Error> {
        Ok(self.rows()?.into_iter().find(|record| &record.key == key))
    }

    fn insert(&self, record: &Record) -> Result<(), Error> {
        let _guard = self.lock("journal.lock")?;
        let mut rows = self.rows()?;
        if rows
            .iter()
            .any(|r| r.key == record.key || r.original.dispatch_id == record.original.dispatch_id)
        {
            return Err(Error::Conflict);
        }
        if rows.iter().any(|r| {
            r.target.profile == record.target.profile
                && matches!(
                    r.stage,
                    Stage::Intent | Stage::Accepted(_) | Stage::Uncertain
                )
        }) {
            return Err(Error::Busy);
        }
        rows.push(record.clone());
        self.save(&rows, &record.stage)
    }

    fn replace(&self, previous: &Record, next: &Stage) -> Result<(), Error> {
        let _guard = self.lock("journal.lock")?;
        let mut rows = self.rows()?;
        let Some(row) = rows.iter_mut().find(|r| *r == previous) else {
            return Err(Error::Conflict);
        };
        row.stage = next.clone();
        self.save(&rows, next)
    }
}

fn claim() -> Claim {
    Claim {
        instance: Instance {
            principal: "test-user".into(),
            run_id: "run1".into(),
            accepted_versions: vec!["video-v1".into()],
            slots: 1,
        },
        key: Key {
            binding_id: "test-binding".into(),
            invocation_id: "test-invocation".into(),
        },
        target: Target {
            principal: "test-user".into(),
            profile: "A".into(),
            account: "local-account".into(),
            site: "fixture".into(),
            proxy: "direct".into(),
            operation_version: "video-v1".into(),
            input_digest: "input-digest".into(),
            required_media: Media {
                content_type: "video/mp4".into(),
                duration_ms: 5000,
                width: 1280,
                height: 720,
                first_frame_digest: "first-frame".into(),
            },
        },
        dispatch: Dispatch {
            dispatch_id: "dispatch1".into(),
            lease_id: "lease1".into(),
            request_key: "delivery1".into(),
        },
        reconcile: false,
    }
}

fn ready() -> Facts {
    Facts {
        binding_authorized: true,
        lease_valid: true,
        cancelled: false,
        profile_and_proxy_ready: true,
        identity_matches_now: true,
        version_accepted: true,
        user_enabled: true,
        input_authorized: true,
        exclusive_slot: true,
        cost: Cost::Free,
    }
}

type ChangeFacts = fn(&mut Facts);

#[derive(Default)]
struct Fixture {
    uploads: usize,
    submits: usize,
    lookups: usize,
    sent: Vec<Receipt>,
    checks: usize,
    change: Option<(usize, ChangeFacts)>,
    disconnect: bool,
    waiting: bool,
    unknown: bool,
    corrupt: Option<fn(&mut Proof)>,
    lose_ack: bool,
    wrong_ack: bool,
}

impl Ports for Fixture {
    fn facts(&mut self, _: &Claim) -> Facts {
        self.checks += 1;
        let mut facts = ready();
        if let Some((from, change)) = self.change
            && self.checks >= from
        {
            change(&mut facts);
        }
        facts
    }
    fn upload(&mut self, _: &Claim) -> bool {
        self.uploads += 1;
        true
    }
    fn submit(&mut self, _: &Claim) -> Submission {
        self.submits += 1;
        if self.disconnect {
            Submission::Uncertain
        } else {
            Submission::Accepted("operation".into())
        }
    }
    fn lookup(&mut self, claim: &Claim, operation: Option<&str>) -> Lookup {
        self.lookups += 1;
        if let Some(op) = operation {
            assert_eq!(op, "operation");
        }
        if self.unknown || self.submits == 0 {
            return Lookup::Unknown;
        }
        if self.waiting {
            return Lookup::Pending;
        }
        let mut proof = Proof {
            key: claim.key.clone(),
            target: claim.target.clone(),
            artifact: Artifact {
                operation_ref: "operation".into(),
                object_ref: "controlled-object".into(),
                digest: "result-digest".into(),
                media: claim.target.required_media.clone(),
            },
        };
        if let Some(corrupt) = self.corrupt {
            corrupt(&mut proof);
        }
        Lookup::Found(Box::new(proof))
    }
    fn deliver(&mut self, receipt: &Receipt) -> Ack {
        self.sent.push(receipt.clone());
        if self.lose_ack {
            return Ack::Lost;
        }
        let mut ack = receipt.clone();
        if self.wrong_ack {
            ack.dispatch.dispatch_id = "other".into();
        }
        Ack::Confirmed(Box::new(ack))
    }
}

fn tmp() -> Result<TempDir, Error> {
    tempfile::tempdir().map_err(storage)
}

#[test]
fn no_new_submission_after_an_interrupted_commit() -> Result<(), Error> {
    let faults: [fn(&Stage) -> bool; 4] = [
        |s| matches!(s, Stage::Accepted(_)),
        |s| matches!(s, Stage::Resolved(_)),
        |s| matches!(s, Stage::Receipt(_, Delivery::Pending)),
        |s| matches!(s, Stage::Receipt(_, Delivery::Confirmed)),
    ];
    for fault in faults {
        let root = tmp()?;
        let mut fixture = Fixture::default();
        let mut job = claim();
        {
            let mut disk = Disk::open(&root);
            disk.fail = Some(fault);
            assert_eq!(execute(&disk, &mut fixture, &job), Err(Error::Storage));
        }
        job.instance.run_id = "reconnected".into();
        let result = execute(&Disk::open(&root), &mut fixture, &job)?;
        assert_eq!(result, Outcome::Delivery(Delivery::Confirmed));
        assert_eq!((fixture.uploads, fixture.submits), (1, 1));
        assert!(fixture.sent.windows(2).all(|pair| pair[0] == pair[1]));
        let after = fixture.sent.len();
        execute(&Disk::open(&root), &mut fixture, &job)?;
        assert_eq!(fixture.sent.len(), after);
    }
    Ok(())
}

#[test]
fn disconnect_then_lost_ack_replays_only_the_fixed_receipt() -> Result<(), Error> {
    let root = tmp()?;
    let mut fixture = Fixture {
        disconnect: true,
        lose_ack: true,
        ..Fixture::default()
    };
    let mut job = claim();
    assert_eq!(
        execute(&Disk::open(&root), &mut fixture, &job)?,
        Outcome::ManualReview
    );
    job.reconcile = true;
    fixture.unknown = true;
    assert_eq!(
        execute(&Disk::open(&root), &mut fixture, &job)?,
        Outcome::ManualReview
    );
    fixture.unknown = false;
    assert_eq!(
        execute(&Disk::open(&root), &mut fixture, &job)?,
        Outcome::Delivery(Delivery::Pending)
    );
    fixture.lose_ack = false;
    let lookups = fixture.lookups;
    fixture.change = Some((1, |f| f.profile_and_proxy_ready = false));
    let mut other = job.clone();
    other.dispatch.lease_id = "reassigned".into();
    assert_eq!(
        execute(&Disk::open(&root), &mut fixture, &other),
        Err(Error::Conflict)
    );
    assert_eq!(
        execute(&Disk::open(&root), &mut fixture, &job)?,
        Outcome::Delivery(Delivery::Confirmed)
    );
    assert_eq!(fixture.lookups, lookups);
    assert_eq!((fixture.submits, fixture.sent.len()), (1, 2));
    assert_eq!(fixture.sent[0], fixture.sent[1]);
    Ok(())
}

#[test]
fn recheck_before_upload_and_submission() -> Result<(), Error> {
    let changes: [ChangeFacts; 11] = [
        |f| f.identity_matches_now = false,
        |f| f.cost = Cost::Unknown,
        |f| f.cost = Cost::Paid,
        |f| f.binding_authorized = false,
        |f| f.lease_valid = false,
        |f| f.cancelled = true,
        |f| f.input_authorized = false,
        |f| f.user_enabled = false,
        |f| f.profile_and_proxy_ready = false,
        |f| f.version_accepted = false,
        |f| f.exclusive_slot = false,
    ];
    for change in changes {
        for step in 1..=3 {
            let root = tmp()?;
            let mut fixture = Fixture {
                change: Some((step, change)),
                ..Fixture::default()
            };
            assert_eq!(
                execute(&Disk::open(&root), &mut fixture, &claim())?,
                Outcome::Blocked
            );
            assert_eq!(fixture.uploads, usize::from(step == 3));
            assert_eq!(fixture.submits, 0);
            assert!(fixture.sent.is_empty());
        }
    }
    Ok(())
}

#[test]
fn reject_invalid_result_origin_or_media() -> Result<(), Error> {
    let changes: [fn(&mut Proof); 8] = [
        |p| p.target.account = "substitute".into(),
        |p| p.key.invocation_id = "other".into(),
        |p| p.artifact.operation_ref = "other".into(),
        |p| p.artifact.media.content_type = "text/plain".into(),
        |p| p.artifact.media.duration_ms = 1000,
        |p| p.artifact.media.width = 1,
        |p| p.artifact.media.height = 1,
        |p| p.artifact.media.first_frame_digest = "other".into(),
    ];
    for corrupt in changes {
        let root = tmp()?;
        let mut fixture = Fixture {
            corrupt: Some(corrupt),
            ..Fixture::default()
        };
        assert_eq!(
            execute(&Disk::open(&root), &mut fixture, &claim())?,
            Outcome::ManualReview
        );
        assert!(fixture.sent.is_empty());
        assert_eq!(fixture.submits, 1);
    }
    Ok(())
}

#[test]
fn stale_or_mismatched_confirmation_is_quarantined() -> Result<(), Error> {
    for wrong_ack in [true, false] {
        let root = tmp()?;
        let mut fixture = Fixture {
            lose_ack: true,
            ..Fixture::default()
        };
        let job = claim();
        execute(&Disk::open(&root), &mut fixture, &job)?;
        fixture.lose_ack = false;
        fixture.wrong_ack = wrong_ack;
        if !wrong_ack {
            fixture.change = Some((1, |f| f.cancelled = true));
        }
        assert_eq!(
            execute(&Disk::open(&root), &mut fixture, &job)?,
            Outcome::Delivery(Delivery::Quarantined)
        );
        fixture.change = None;
        let count = fixture.sent.len();
        assert_eq!(
            execute(&Disk::open(&root), &mut fixture, &job)?,
            Outcome::Delivery(Delivery::Quarantined)
        );
        assert_eq!(fixture.sent.len(), count);
    }
    Ok(())
}

#[test]
fn unresolved_target_blocks_resubmission_and_cross_site_reuse() -> Result<(), Error> {
    let root = tmp()?;
    let job = claim();
    let disk = Disk::open(&root);
    let mut fixture = Fixture {
        waiting: true,
        ..Fixture::default()
    };
    let lock = disk.acquire(&job.target.profile)?;
    assert_eq!(
        execute(&Disk::open(&root), &mut fixture, &job),
        Err(Error::Busy)
    );
    drop(lock);
    assert_eq!(execute(&disk, &mut fixture, &job)?, Outcome::Waiting);
    let changes: [fn(&mut Target); 4] = [
        |t| t.input_digest = "other".into(),
        |t| t.operation_version = "v2".into(),
        |t| t.account = "other".into(),
        |t| t.proxy = "other".into(),
    ];
    for change in changes {
        let mut conflict = job.clone();
        change(&mut conflict.target);
        assert_eq!(
            execute(&disk, &mut fixture, &conflict),
            Err(Error::Conflict)
        );
    }
    let mut other = job.clone();
    other.key.invocation_id = "new".into();
    other.dispatch.dispatch_id = "new".into();
    other.target.site = "second".into();
    assert_eq!(execute(&disk, &mut fixture, &other), Err(Error::Busy));
    assert_eq!(fixture.submits, 1);
    Ok(())
}

#[test]
fn no_submission_without_durable_intent_or_when_reconciliation_lacks_evidence() -> Result<(), Error>
{
    let root = tmp()?;
    let mut fixture = Fixture::default();
    let mut job = claim();
    job.reconcile = true;
    assert_eq!(
        execute(&Disk::open(&root), &mut fixture, &job)?,
        Outcome::ManualReview
    );
    job.reconcile = false;
    let mut disk = Disk::open(&root);
    disk.fail = Some(|_| true);
    assert_eq!(execute(&disk, &mut fixture, &job), Err(Error::Storage));
    fs::write(root.path().join("records.json"), b"truncated").map_err(storage)?;
    assert_eq!(
        execute(&Disk::open(&root), &mut fixture, &job),
        Err(Error::Storage)
    );
    assert_eq!(fixture.submits, 0);
    Ok(())
}

#[test]
fn intent_without_a_site_reference_never_grants_submission_rights() -> Result<(), Error> {
    let root = tmp()?;
    let job = claim();
    let original = Record {
        instance: job.instance.clone(),
        key: job.key.clone(),
        target: job.target.clone(),
        original: job.dispatch.clone(),
        stage: Stage::Intent,
    };
    Disk::open(&root).insert(&original)?;
    assert_eq!(Disk::open(&root).insert(&original), Err(Error::Conflict));
    let mut fixture = Fixture::default();
    assert_eq!(
        execute(&Disk::open(&root), &mut fixture, &job)?,
        Outcome::ManualReview
    );
    assert_eq!(
        (fixture.submits, fixture.uploads, fixture.lookups),
        (0, 0, 1)
    );
    assert_eq!(Disk::open(&root).read(&job.key)?, Some(original));
    Ok(())
}

#[test]
fn reassigned_target_quarantines_pending_receipt_without_switching_accounts() -> Result<(), Error> {
    let root = tmp()?;
    let job = claim();
    let mut fixture = Fixture {
        lose_ack: true,
        ..Fixture::default()
    };
    assert_eq!(
        execute(&Disk::open(&root), &mut fixture, &job)?,
        Outcome::Delivery(Delivery::Pending)
    );
    let mut changed = job.clone();
    changed.target.account = "substitute".into();
    assert_eq!(
        execute(&Disk::open(&root), &mut fixture, &changed),
        Err(Error::Conflict)
    );
    assert_eq!(
        execute(&Disk::open(&root), &mut fixture, &job)?,
        Outcome::Delivery(Delivery::Quarantined)
    );
    assert_eq!((fixture.submits, fixture.sent.len()), (1, 1));
    Ok(())
}
