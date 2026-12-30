use super::*;
use image_view::{Command, Reply, Version};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

struct Fixture {
    active: AtomicBool,
    opened: AtomicUsize,
    sent: AtomicUsize,
    files: Files,
    reference: Vec<u8>,
}
impl Device for Fixture {
    fn active(&self, _: &str, _: &str) -> bool {
        self.active.load(Ordering::Relaxed)
    }
    fn resume(&self, p: &str, origin: &str) -> Result<Option<Assignment>> {
        assert_eq!(origin, "fixture-op");
        self.claim(p)
    }
    fn claim(&self, _: &str) -> Result<Option<Assignment>> {
        Ok(Some(Assignment {
            origin: "fixture-op".into(),
            prompt: "cup".into(),
            references: vec![self.reference.clone(); 2],
        }))
    }
    fn deliver(&self, p: &str, o: &str, key: &str) -> Result<String> {
        assert_eq!(o, "fixture-op");
        assert_eq!(self.files.load(p, key, true)?, self.reference);
        if self.sent.fetch_add(1, Ordering::Relaxed) == 0 {
            return Err("lost acknowledgement");
        }
        Ok("existing-receipt".into())
    }
    fn abandon(&self, _: &str, _: &str) -> Result<()> {
        Ok(())
    }
    fn page(&self, _: &str, _: i64, _: &str, _: bool) -> Result<()> {
        self.opened.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
    fn store(&self, p: &str, bytes: &[u8]) -> Result<Photo> {
        self.files.store(p, bytes)
    }
    fn read(&self, p: &str, key: &str, for_delivery: bool) -> Result<Photo> {
        self.files.preview(p, key, for_delivery)
    }
    fn import(&self, p: &str, path: Option<PathBuf>) -> Result<Option<Photo>> {
        self.files.import(p, path)
    }
}
fn draft(reply: Reply) -> Result<image_view::Draft> {
    let Reply::Loaded(Some(value), _) = reply else {
        return Err("missing draft");
    };
    Ok(value)
}
fn open(v: &Version) -> Command {
    Command::Open {
        version: v.clone(),
        browser_revision: 1,
        new_page: true,
    }
}

#[test]
fn review_restart_and_deliver_once() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let db = dir.path().join("drafts.db");
    let mut buf = std::io::Cursor::new(vec![]);
    image::DynamicImage::new_rgb8(2, 3).write_to(&mut buf, image::ImageFormat::Png)?;
    let p = "a".repeat(32);
    let mut flow = Flow {
        repo: Local::open(&db)?,
        device: Fixture {
            active: AtomicBool::new(false),
            opened: AtomicUsize::new(0),
            sent: AtomicUsize::new(0),
            files: Files(dir.path().to_owned()),
            reference: buf.into_inner(),
        },
    };
    let start = draft(flow.handle(&p, Command::Claim)?)?;
    assert!(start.from_queue && !start.handed_off);
    assert_eq!(start.references.len(), 2);
    assert!(flow.handle(&p, open(&start.version)).is_err());
    assert!(flow.handle(&"b".repeat(32), open(&start.version)).is_err());
    assert_eq!(flow.device.opened.load(Ordering::Relaxed), 0);
    flow.device.active.store(true, Ordering::Relaxed);
    let handed = draft(flow.handle(&p, open(&start.version))?)?;
    assert!(handed.handed_off);
    let resumed = draft(flow.handle(&p, Command::Claim)?)?;
    assert!(resumed.handed_off);
    assert_eq!(resumed.version.id, handed.version.id);
    let key = handed.references[0].key.clone();
    let picked = draft(flow.handle(&p, Command::Select(handed.version.clone(), key))?)?;
    assert!(picked.selected.is_some() && picked.delivered.is_none());
    assert!(flow.handle(&p, Command::Abandon(handed.version)).is_err());
    assert!(flow.handle(&p, Command::Deliver(picked.version)).is_err());
    flow.repo = Local::open(&db)?;
    let recovered = draft(flow.handle(&p, Command::Load)?)?;
    assert!(recovered.delivered.is_none());
    let done = draft(flow.handle(&p, Command::Deliver(recovered.version))?)?;
    assert_eq!(done.delivered.as_deref(), Some("existing-receipt"));
    assert_eq!(flow.device.opened.load(Ordering::Relaxed), 1);
    let next = draft(flow.handle(
        &p,
        Command::Save {
            version: None,
            prompt: "new".into(),
            references: vec![],
        },
    )?)?;
    assert!(!next.from_queue && !next.handed_off);
    assert!(flow.handle(&p, Command::Claim).is_err());
    flow.handle(&p, Command::Abandon(next.version))?;
    assert!(flow.handle(&p, Command::Claim).is_err());
    Ok(())
}
