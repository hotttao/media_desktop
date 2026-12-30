//! One opt-in interactive queue per process. Only the local operator picks a
//! profile. Catalog never supplies a directory, browser target or command.
use super::*;
use crate::images::Assignment;
use std::{sync::Mutex, thread, time::Instant};

#[cfg(test)]
mod tests;

type UiResult<T> = std::result::Result<T, &'static str>;
const INVALID: &str = "任务、浏览器或图片与原记录不符，已停止交付";
const UNAVAILABLE: &str = "无法确认工作流任务，请检查配置与连接后用原记录重试";
const EXPIRED: &str = "任务已取消或租约失效，请核对原任务";
const BEAT: Duration = Duration::from_secs(20);
const LIMIT: Duration = Duration::from_secs(30 * 60);

static WORKER: Mutex<Option<Worker>> = Mutex::new(None);

struct Worker {
    config: Config,
    journal: Journal,
    /// A new marker invalidates the old timer even when a lease is recovered.
    timer: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Ticket {
    lease: Value,
    origin: String,
    fingerprint: String,
}

#[derive(Serialize, Deserialize)]
enum State {
    Claim {
        key: String,
        job: Option<String>,
        previous: Option<Ticket>,
    },
    Held(Ticket),
    Pausing {
        ticket: Ticket,
        key: String,
    },
    Sending {
        ticket: Ticket,
        key: String,
        digest: String,
    },
}

#[derive(Serialize, Deserialize)]
struct Delivered {
    digest: String,
    resource: String,
}

fn configured(profile: &str) -> UiResult<Config> {
    if profile.len() != 32
        || !profile.bytes().all(|ch| ch.is_ascii_hexdigit())
        || env::var("MEDIA_CHATGPT_PROFILE").as_deref() != Ok(profile)
    {
        return Err("请使用 MEDIA_CHATGPT_PROFILE 指定的浏览器领取任务");
    }
    let config = Config {
        subject: profile.to_owned(),
        device: env::var("MEDIA_CATALOG_DEVICE").unwrap_or_else(|_| "chatgpt".into()),
        url: env::var("MEDIA_CATALOG_URL").map_err(|_| "请先设置 MEDIA_CATALOG_URL")?,
        dir: env::var("MEDIA_CATALOG_STATE_DIR")
            .map_err(|_| "请先设置 MEDIA_CATALOG_STATE_DIR")?
            .into(),
        token: env::var("CATALOG_WORKER_TOKEN").map_err(|_| "请先配置专用设备凭据")?,
        job: env::var_os("MEDIA_CATALOG_JOB_ID")
            .map(|v| v.into_string().map_err(|_| INVALID))
            .transpose()?,
    };
    config
        .validate_target(false)
        .map_err(|_| "请检查专用队列、凭据和本机 Workflow 地址")?;
    Ok(config)
}

fn with_worker<T>(profile: &str, action: impl FnOnce(&mut Worker) -> Result<T>) -> UiResult<T> {
    let mut slot = WORKER.lock().map_err(|_| UNAVAILABLE)?;
    if slot.is_none() {
        let config = configured(profile)?;
        let journal = Journal::open(&config)
            .map_err(|_| "请使用专用的私有目录，检查当前凭据和队列是否与原记录一致")?;
        *slot = Some(Worker {
            config,
            journal,
            timer: None,
        });
    }
    let w = slot.as_mut().ok_or(UNAVAILABLE)?;
    if w.config.subject != profile {
        return Err(INVALID);
    }
    let result = action(w);
    if let Err(e) = &result
        && matches!(e.downcast_ref::<Failure>(), Some(Failure::LostLease))
    {
        w.timer = None;
    }
    result.map_err(|e| match e.downcast_ref::<Failure>() {
        Some(Failure::TargetMismatch | Failure::InvalidVideo) => INVALID,
        Some(Failure::LostLease) => EXPIRED,
        _ => UNAVAILABLE,
    })
}

pub(crate) fn claim(profile_id: &str) -> UiResult<Option<Assignment>> {
    take(profile_id, None)
}

pub(crate) fn resume(profile_id: &str, origin: &str) -> UiResult<Option<Assignment>> {
    take(profile_id, Some(origin))
}

fn take(profile_id: &str, expected: Option<&str>) -> UiResult<Option<Assignment>> {
    with_worker(profile_id, |worker| {
        if let Some(origin) = expected {
            worker.require_origin(origin)?;
        }
        let assignment = worker.claim()?;
        if let Some(ref job) = assignment
            && worker.timer.is_none()
        {
            let timer = request_key();
            let origin = job.origin.clone();
            let id = timer.clone();
            thread::Builder::new()
                .name("image-lease".into())
                .spawn(move || heartbeat(id, origin))?;
            worker.timer = Some(timer);
        }
        Ok(assignment)
    })
}

fn heartbeat(id: String, origin: String) {
    let start = Instant::now();
    loop {
        thread::sleep(BEAT);
        let Ok(mut slot) = WORKER.lock() else { return };
        let Some(w) = slot.as_mut().filter(|w| w.timer.as_ref() == Some(&id)) else {
            return;
        };
        if start.elapsed() >= LIMIT {
            // A handoff might already have happened. Never infer a safe resend.
            let _ = w.pause(&origin);
            w.timer = None;
            return;
        }
        if w.refresh(&origin).is_err() {
            w.timer = None;
            return;
        }
    }
}

pub(crate) fn active(profile_id: &str, origin: &str) -> bool {
    with_worker(profile_id, |w| {
        if w.timer.is_none() {
            return Ok(false);
        }
        w.refresh(origin).map(|_| true)
    })
    .unwrap_or(false)
}

pub(crate) fn deliver(profile_id: &str, origin: &str, image: &[u8]) -> UiResult<String> {
    with_worker(profile_id, |w| w.deliver(origin, image))
}

pub(crate) fn abandon(profile_id: &str, origin: &str) -> UiResult<()> {
    with_worker(profile_id, |w| w.pause(origin))
}

pub(crate) fn shutdown() {
    // Stop renewing. Preserve the journal so restart can reconcile the exact
    // job (including an unconfirmed receipt) without another website action.
    if let Ok(mut slot) = WORKER.lock() {
        *slot = None;
    }
}

impl Ticket {
    fn check(c: &Config, value: &Value) -> Result<Self> {
        let job = canonical_id(&value["job_id"])?;
        let op = canonical_id(&value["operation_id"])?;
        let lease = canonical_id(&value["lease_id"])?;
        let node = &value["node"];
        let inputs = value["inputs"].as_object().ok_or(Failure::TargetMismatch)?;
        if c.job.as_ref().is_some_and(|id| id != job)
            || node["key"] != "invoke"
            || node["capability"] != "chatgpt.image"
            || node["binding"] != format!("pull:{}", c.device)
            || node["interactive_image"] != true
            || node["prompt"]
                .as_str()
                .is_none_or(|s| s.trim().is_empty() || s.contains('\0') || s.chars().count() > 7500)
            || inputs.len() > 4
            || !value["reconcile"].is_boolean()
        {
            return Err(Box::new(Failure::TargetMismatch));
        }
        canonical_id(&node["definition_id"])?;
        for i in 1..=inputs.len() {
            canonical_id(&value["inputs"][format!("image_{i:02}")])?;
        }
        let origin = hash(&serde_json::to_vec(&[
            &c.url,
            &c.device,
            &c.subject,
            &hash(c.token.as_bytes()),
            job,
            op,
        ])?);
        let fingerprint = hash(&serde_json::to_vec(&(node, inputs))?);
        Ok(Self {
            origin,
            fingerprint,
            lease: json!({"job_id":job,"operation_id":op,"lease_id":lease}),
        })
    }

    fn renewed(&self, c: &Config) -> Result<Value> {
        let value = c.call("renew_job_step", self.lease.clone(), Some(&request_key()))?;
        let current = Self::check(c, &value)?;
        if self.lease != current.lease
            || self.origin != current.origin
            || self.fingerprint != current.fingerprint
        {
            return Err(Box::new(Failure::TargetMismatch));
        }
        Ok(value)
    }

    fn assignment(&self, c: &Config, value: &Value) -> Result<Assignment> {
        let mut references = Vec::new();
        let inputs = value["inputs"].as_object().ok_or(Failure::TargetMismatch)?;
        for i in 1..=inputs.len() {
            let id = canonical_id(&value["inputs"][format!("image_{i:02}")])?;
            let data = c.call(
                "get_resource",
                json!({"resource_id":id,"include_content":true,"lease":self.lease}),
                None,
            )?;
            if data["definition_id"] != value["node"]["definition_id"]
                || !matches!(data["mime_type"].as_str(), Some("image/png" | "image/jpeg"))
            {
                return Err(Box::new(Failure::TargetMismatch));
            }
            let (encoded, _) = Config::validate_image(id, &data)?;
            references.push(STANDARD.decode(encoded)?);
        }
        Ok(Assignment {
            origin: self.origin.clone(),
            prompt: value["node"]["prompt"]
                .as_str()
                .ok_or(Failure::TargetMismatch)?
                .to_owned(),
            references,
        })
    }
}

impl Worker {
    // Recovering a draft must never advance the queue or attach another job.
    fn require_origin(&self, origin: &str) -> Result<()> {
        let previous = match self.journal.read::<State>(PENDING)? {
            Some(
                State::Held(ticket)
                | State::Claim {
                    previous: Some(ticket),
                    ..
                },
            ) => ticket,
            None => return Err(Box::new(Failure::LostLease)),
            _ => return Err(Box::new(Failure::TargetMismatch)),
        };
        if previous.origin != origin {
            return Err(Box::new(Failure::TargetMismatch));
        }
        Ok(())
    }

    fn claim(&mut self) -> Result<Option<Assignment>> {
        let c = &self.config;
        let old = self.journal.read::<State>(PENDING)?;
        let (key, job, previous) = match old {
            None => (request_key(), c.job.clone(), None),
            Some(State::Claim { key, job, previous }) => (key, job, previous),
            Some(State::Held(t)) => match t.renewed(c) {
                Ok(v) => return t.assignment(c, &v).map(Some),
                Err(e) if matches!(e.downcast_ref::<Failure>(), Some(Failure::LostLease)) => {
                    self.timer = None;
                    (
                        request_key(),
                        Some(canonical_id(&t.lease["job_id"])?.to_owned()),
                        Some(t),
                    )
                }
                Err(e) => return Err(e),
            },
            Some(State::Pausing { ticket, .. }) => {
                self.pause(&ticket.origin)?;
                return Ok(None);
            }
            // Only the operator can retry a previous selection, using the
            // exact same file. Never take another job over an unknown receipt.
            Some(State::Sending { .. }) => return Err(Box::new(Failure::TargetMismatch)),
        };
        if c.job.is_some() && job != c.job {
            return Err(Box::new(Failure::TargetMismatch));
        }
        let mut q = json!({"binding":format!("pull:{}",c.device)});
        if let Some(ref id) = job {
            q["job_id"] = json!(id);
        }
        self.journal.write(
            PENDING,
            &State::Claim {
                key: key.clone(),
                job: job.clone(),
                previous: previous.clone(),
            },
        )?;
        let value = c.call("claim_job_step", q, Some(&key))?;
        if value.is_null() {
            self.journal.finish(None)?;
            self.timer = None;
            return Ok(None);
        }
        let ticket = Ticket::check(c, &value)?;
        if job.as_ref().is_some_and(|id| ticket.lease["job_id"] != *id) {
            return Err(Box::new(Failure::TargetMismatch));
        }
        let trusted = match previous {
            Some(ref t) => t.origin == ticket.origin && t.fingerprint == ticket.fingerprint,
            None => value["reconcile"] == false,
        };
        if !trusted {
            self.journal.write(
                PENDING,
                &State::Pausing {
                    ticket: ticket.clone(),
                    key: request_key(),
                },
            )?;
            self.pause(&ticket.origin)?;
            return Err(Box::new(Failure::TargetMismatch));
        }
        self.journal.write(PENDING, &State::Held(ticket.clone()))?;
        // Even a claim replayed by request_key after a crash must still own
        // the lease before we show a prompt or request a reference.
        let fresh = ticket.renewed(c)?;
        ticket.assignment(c, &fresh).map(Some)
    }

    fn refresh(&self, origin: &str) -> Result<()> {
        match self.journal.read::<State>(PENDING)? {
            Some(State::Held(ticket)) if ticket.origin == origin => {
                ticket.renewed(&self.config).map(|_| ())
            }
            _ => Err(Box::new(Failure::TargetMismatch)),
        }
    }

    fn pause(&mut self, origin: &str) -> Result<()> {
        let (ticket, key) = match self.journal.read::<State>(PENDING)? {
            Some(State::Held(t)) if t.origin == origin => (t, request_key()),
            Some(State::Pausing { ticket, key }) if ticket.origin == origin => (ticket, key),
            None => return Ok(()),
            _ => return Err(Box::new(Failure::TargetMismatch)),
        };
        self.timer = None;
        self.journal.write(
            PENDING,
            &State::Pausing {
                ticket: ticket.clone(),
                key: key.clone(),
            },
        )?;
        let mut input = ticket.lease.clone();
        input["reason"] = json!("confirmation_required");
        match self.config.call("pause_job_step", input, Some(&key)) {
            Ok(job) if job["status"] == "paused" && job["job_id"] == ticket.lease["job_id"] => {
                self.journal.finish(None)
            }
            Ok(_) => Err(Box::new(Failure::TargetMismatch)),
            Err(e) if matches!(e.downcast_ref::<Failure>(), Some(Failure::LostLease)) => {
                self.journal.finish(Some("expired"))
            }
            Err(e) => Err(e),
        }
    }

    fn deliver(&mut self, origin: &str, bytes: &[u8]) -> Result<String> {
        if origin.len() != 64
            || !origin.bytes().all(|b| b.is_ascii_hexdigit())
            || bytes.len() > 1 << 20
        {
            return Err(Box::new(Failure::TargetMismatch));
        }
        let digest = hash(bytes);
        let archive = format!("delivered-{origin}.json");
        if let Some(saved) = self.journal.read::<Delivered>(&archive)? {
            if saved.digest != digest || !is_id(&saved.resource) {
                return Err(Box::new(Failure::TargetMismatch));
            }
            if matches!(self.journal.read::<State>(PENDING)?,Some(State::Sending{ticket,..}) if ticket.origin==origin)
            {
                self.journal.finish(None)?;
            }
            return Ok(saved.resource);
        }
        let (ticket, key) = match self.journal.read::<State>(PENDING)? {
            Some(State::Held(t)) if t.origin == origin => (t, request_key()),
            Some(State::Sending {
                ticket,
                key,
                digest: saved,
            }) if ticket.origin == origin && digest == saved => (ticket, key),
            _ => return Err(Box::new(Failure::TargetMismatch)),
        };
        let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
        let format = reader.format().ok_or(Failure::TargetMismatch)?;
        let (width, height) = reader
            .into_dimensions()
            .map_err(|_| Failure::TargetMismatch)?;
        if !matches!(format, ImageFormat::Png | ImageFormat::Jpeg)
            || !(1..=12_000_000).contains(&(u64::from(width) * u64::from(height)))
        {
            return Err(Box::new(Failure::TargetMismatch));
        }
        image::load_from_memory_with_format(bytes, format).map_err(|_| Failure::TargetMismatch)?;
        self.journal.write(
            PENDING,
            &State::Sending {
                ticket: ticket.clone(),
                key: key.clone(),
                digest: digest.clone(),
            },
        )?;
        self.timer = None;
        let mut input = ticket.lease.clone();
        input["evidence_kind"] = json!("user_selection");
        input["content_base64"] = json!(STANDARD.encode(bytes));
        let job = match self.config.call("complete_job_step", input, Some(&key)) {
            Ok(job) => job,
            // Catalog checked the immutable receipt key before rejecting this
            // lease. Keep the original operation for deliberate reacquisition.
            Err(e) if matches!(e.downcast_ref::<Failure>(), Some(Failure::LostLease)) => {
                self.journal.write(PENDING, &State::Held(ticket))?;
                return Err(e);
            }
            Err(e) => return Err(e),
        };
        let step = &job["steps"][0];
        let output = canonical_id(&job["outputs"]["image"])?;
        if job["job_id"] != ticket.lease["job_id"]
            || job["status"] != "succeeded"
            || step["operation_id"] != ticket.lease["operation_id"]
            || step["status"] != "succeeded"
            || step["node_key"] != "invoke"
            || step["capability"] != "chatgpt.image"
            || step["binding"] != format!("pull:{}", self.config.device)
            || step["outputs"]["image"] != output
        {
            return Err(Box::new(Failure::TargetMismatch));
        }
        self.journal.write(
            &archive,
            &Delivered {
                digest,
                resource: output.to_owned(),
            },
        )?;
        self.journal.finish(None)?;
        Ok(output.to_owned())
    }
}
