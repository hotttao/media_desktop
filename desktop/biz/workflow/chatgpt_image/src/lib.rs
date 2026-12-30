//! One user confirmation at a time. No browser content or session handle is persisted.
use image_draft::{Draft, Repository, STALE, State};
use image_view::{Command, Photo, Reply, Result, Version};
use std::path::PathBuf;

pub struct Assignment {
    pub origin: String,
    pub prompt: String,
    pub references: Vec<Vec<u8>>,
}

pub trait Device: Send + Sync {
    fn claim(&self, profile: &str) -> Result<Option<Assignment>>;
    fn resume(&self, profile: &str, origin: &str) -> Result<Option<Assignment>>;
    fn active(&self, profile: &str, origin: &str) -> bool;
    fn abandon(&self, profile: &str, origin: &str) -> Result<()>;
    fn deliver(&self, profile: &str, origin: &str, file: &str) -> Result<String>;
    fn store(&self, profile: &str, bytes: &[u8]) -> Result<Photo>;
    fn import(&self, profile: &str, path: Option<PathBuf>) -> Result<Option<Photo>>;
    fn read(&self, profile: &str, key: &str, for_delivery: bool) -> Result<Photo>;
    fn page(&self, profile: &str, browser_revision: i64, draft: &str, new_page: bool)
    -> Result<()>;
}

pub struct Flow<R, D> {
    pub repo: R,
    pub device: D,
}
impl<R: Repository, D: Device> Flow<R, D> {
    fn show(&self, d: Draft, note: &'static str) -> Result<Reply> {
        let read = |file: &String| self.device.read(&d.profile, file, false);
        if d.state == State::Abandoned {
            return Ok(Reply::Loaded(None, note));
        }
        let draft = image_view::Draft {
            references: d.references.iter().map(read).collect::<Result<_>>()?,
            selected: d.selected.as_ref().map(read).transpose()?,
            delivered: d.delivered,
            version: Version {
                id: d.id,
                revision: d.revision,
            },
            prompt: d.prompt,
            from_queue: d.origin.is_some(),
            handed_off: d.state != State::Editing,
            isolated: d.state == State::Isolated,
        };
        Ok(Reply::Loaded(Some(draft), note))
    }
    fn current(&self, p: &str, v: &Version) -> Result<Draft> {
        self.repo
            .latest(p)?
            .filter(|d| d.id == v.id && d.revision == v.revision)
            .ok_or(STALE)
    }
    fn check(&self, d: &Draft) -> Result<()> {
        if let Some(o) = &d.origin
            && !self.device.active(&d.profile, o)
        {
            return Err("任务已失去租约，请重新领取并核对原任务。");
        }
        Ok(())
    }
    fn receive(&self, p: &str) -> Result<Reply> {
        let existing = self.repo.latest(p)?.filter(|d| !d.complete());
        if existing.as_ref().is_some_and(|d| d.origin.is_none()) {
            return Err("请先完成或放弃此浏览器中的本机草稿。");
        }
        let task = match existing.as_ref().and_then(|d| d.origin.as_deref()) {
            Some(origin) => self.device.resume(p, origin)?,
            None => self.device.claim(p)?,
        }
        .ok_or("没有可领取的任务。")?;
        if let Some(d) = existing {
            if d.origin.as_ref() != Some(&task.origin)
                || d.prompt != task.prompt
                || d.references.len() != task.references.len()
            {
                return Err(STALE);
            }
            for (k, b) in d.references.iter().zip(&task.references) {
                if self.device.store(p, b)?.key != *k {
                    return Err(STALE);
                }
            }
            return self.show(d, "已恢复原任务，请核对网页是否已发送。");
        }
        let files = task
            .references
            .iter()
            .map(|b| self.device.store(p, b).map(|f| f.key))
            .collect::<Result<_>>()?;
        let d = Draft::new(
            uuid::Uuid::new_v4().to_string(),
            p.into(),
            Some(task.origin),
            task.prompt,
            files,
        )?;
        self.repo.insert(&d)?;
        self.show(d, "已领取，任务内容已锁定。请核对浏览器与登录账号。")
    }

    pub fn handle(&self, p: &str, cmd: Command) -> Result<Reply> {
        match cmd {
            Command::Load => match self.repo.latest(p)? {
                Some(d) => self.show(d, ""),
                None => Ok(Reply::Loaded(None, "")),
            },
            Command::Import(path) => self.device.import(p, path).map(Reply::Imported),
            Command::Claim => self.receive(p),
            Command::Save {
                version,
                prompt,
                references,
            } => {
                if references.len() > 4 {
                    return Err("最多使用四张参考图。");
                }
                for k in &references {
                    self.device.read(p, k, false)?;
                }
                let d = if let Some(version) = version {
                    let mut d = self.current(p, &version)?;
                    d.edit(prompt, references)?;
                    self.repo.update(&mut d)?;
                    d
                } else {
                    let d = Draft::new(
                        uuid::Uuid::new_v4().to_string(),
                        p.into(),
                        None,
                        prompt,
                        references,
                    )?;
                    self.repo.insert(&d)?;
                    d
                };
                self.show(d, "已保存到本机。")
            }
            Command::Open {
                version,
                browser_revision,
                new_page,
            } => {
                let mut d = self.current(p, &version)?;
                self.check(&d)?;
                for k in &d.references {
                    self.device.read(p, k, false)?;
                }
                if d.state == State::Editing {
                    d.handoff()?;
                    self.repo.update(&mut d)?;
                } else if d.state != State::HandedOff {
                    return Err(STALE);
                }
                let message = match self.device.page(p, browser_revision, &d.id, new_page) {
                    Ok(()) => "已打开专用页。请在网页核对账号，粘贴提示词、附图并发送。",
                    Err(e) => e,
                };
                self.show(d, message)
            }
            Command::Select(version, key) => {
                let mut d = self.current(p, &version)?;
                self.check(&d)?;
                self.device.read(p, &key, d.origin.is_some())?;
                d.select(key)?;
                self.repo.update(&mut d)?;
                self.show(d, "已选图。原文件保留在本机。")
            }
            Command::Deliver(v) => {
                let mut d = self.current(p, &v)?;
                if d.state != State::Selected || d.delivered.is_some() {
                    return Err(STALE);
                }
                let key = d.selected.as_deref().ok_or(STALE)?;
                let origin = d.origin.as_deref().ok_or(STALE)?;
                let resource = self.device.deliver(p, origin, key)?;
                d.delivered = Some(resource);
                self.repo.update(&mut d)?;
                self.show(d, "Workflow 已确认交付。")
            }
            Command::Abandon(v) => {
                let mut d = self.current(p, &v)?;
                d.abandon()?;
                if let Some(o) = &d.origin {
                    self.device.abandon(p, o)?;
                }
                self.repo.update(&mut d)?;
                if d.state == State::Isolated {
                    self.show(d, "交付已隔离。本机保留选图记录。")
                } else {
                    Ok(Reply::Loaded(
                        None,
                        "已放弃草稿。网页中已经发送的请求不会撤回。",
                    ))
                }
            }
        }
    }
}
