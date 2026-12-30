//! Loopback Catalog clients. Site execution uses its own opt-in queue and journal.
pub(crate) mod images;
mod journal;
pub(crate) mod muse;
#[cfg(test)]
mod tests;
mod transport;

use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::DateTime;
use image::{ImageFormat, ImageReader};
use journal::{Journal, PENDING};
use ring::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    env, fmt,
    io::Cursor,
    path::PathBuf,
    time::{Duration, SystemTime},
};
use uuid::Uuid;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

pub fn run() -> Result<()> {
    let config = Config {
        url: env::var("MEDIA_CATALOG_URL")?,
        token: env::var("CATALOG_WORKER_TOKEN")
            .map_err(|_| "missing or invalid Catalog credential")?,
        subject: env::var("MEDIA_CATALOG_TEST_SUBJECT")?,
        device: env::var("MEDIA_CATALOG_DEVICE")?,
        job: env::var_os("MEDIA_CATALOG_JOB_ID")
            .map(|v| v.into_string().map_err(|_| "invalid job filter"))
            .transpose()?,
        dir: env::var("MEDIA_CATALOG_STATE_DIR")?.into(),
    };
    match config.once(SystemTime::now)? {
        Some(job) => println!("Catalog builtin.copy verified for job {job}"),
        None => println!("No pending Catalog jobs"),
    }
    Ok(())
}

struct Config {
    url: String,
    token: String,
    subject: String,
    device: String,
    job: Option<String>,
    dir: PathBuf,
}

#[derive(Debug)]
enum Failure {
    Disconnected,
    InvalidVideo,
    LostLease,
    TargetMismatch,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Disconnected => {
                f.write_str("Catalog response lost. Rerun with the same state directory.")
            }
            Self::InvalidVideo => f.write_str("Catalog rejected video"),
            Self::LostLease => write!(f, "Catalog lease expired or cancelled"),
            Self::TargetMismatch => write!(f, "unexpected Catalog operation or result"),
        }
    }
}

impl std::error::Error for Failure {}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
struct Claim {
    job_id: String,
    operation_id: String,
    lease_id: String,
    expires_at: String,
    reconcile: bool,
    node: Node,
    inputs: Value,
}

// Retain only the definition of the copy target, never arbitrary tool data.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
struct Node {
    key: String,
    capability: String,
    binding: String,
    definition_id: String,
}

impl Claim {
    fn key(&self) -> Value {
        json!({"job_id":self.job_id, "operation_id":self.operation_id, "lease_id":self.lease_id})
    }

    fn remaining(&self, now: SystemTime) -> Result<Duration> {
        let end: SystemTime = DateTime::parse_from_rfc3339(&self.expires_at)?.into();
        let left = end.duration_since(now).unwrap_or_default();
        if left.is_zero() {
            return Err(Box::new(Failure::LostLease));
        }
        Ok(left)
    }

    fn source(&self) -> Result<&str> {
        canonical_id(&self.inputs["image"])
    }

    fn validate(&self, config: &Config, journal: &Journal) -> Result<()> {
        if !is_id(&self.job_id)
            || !is_id(&self.operation_id)
            || !is_id(&self.lease_id)
            || config.job.as_ref().is_some_and(|job| job != &self.job_id)
            || self.node.capability != "builtin.copy"
            || self.node.binding != format!("pull:{}", config.device)
            || self.node.key.is_empty()
            || !is_id(&self.node.definition_id)
            || self.inputs.as_object().is_none_or(|ports| ports.len() != 1)
        {
            return Err(Box::new(Failure::TargetMismatch));
        }
        self.source()?;
        // Never reuse an operation with different inputs or a different frozen node.
        let intent = hash(&serde_json::to_vec(&(&self.node, &self.inputs))?);
        self.pin(journal, "intent", &intent)
    }

    fn pin(&self, journal: &Journal, kind: &str, fingerprint: &str) -> Result<()> {
        let name = format!("{kind}-{}-{}.json", self.job_id, self.operation_id);
        match journal.read::<String>(&name)? {
            None => journal.write(&name, &fingerprint),
            Some(saved) if saved == fingerprint => Ok(()),
            _ => Err(Box::new(Failure::TargetMismatch)),
        }
    }

    fn step<'a>(&self, job: &'a Value) -> Result<&'a Value> {
        let steps = job["steps"].as_array().ok_or(Failure::TargetMismatch)?;
        let mut matching = steps
            .iter()
            .filter(|step| step["operation_id"] == self.operation_id);
        let step = matching.next().ok_or(Failure::TargetMismatch)?;
        if matching.next().is_some()
            || job["job_id"] != self.job_id
            || step["node_key"] != self.node.key
            || step["capability"] != "builtin.copy"
            || step["binding"] != self.node.binding
            || step["inputs"] != self.inputs
        {
            return Err(Box::new(Failure::TargetMismatch));
        }
        Ok(step)
    }

    fn output(&self, job: &Value) -> Result<String> {
        let step = self.step(job)?;
        if !matches!(
            job["status"].as_str(),
            Some("succeeded" | "waiting" | "queued" | "running")
        ) || step["status"] != "succeeded"
        {
            return Err(Box::new(Failure::TargetMismatch));
        }
        let output = canonical_id(&step["outputs"]["image"])?;
        if output == self.source()? {
            return Err(Box::new(Failure::TargetMismatch));
        }
        Ok(output.to_owned())
    }
}

#[derive(Serialize, Deserialize)]
struct Pending {
    job_filter: Option<String>,
    request_key: String,
    phase: Phase,
}

#[derive(Serialize, Deserialize)]
enum Phase {
    Claim,
    Copy(Claim),
    Renew(Claim),
    Deliver {
        claim: Claim,
        content: String,
        sha256: String,
    },
    Verify {
        claim: Claim,
        output: String,
        sha256: String,
    },
}

fn is_id(id: &str) -> bool {
    Uuid::parse_str(id).is_ok_and(|parsed| parsed.to_string() == id)
}

fn canonical_id(value: &Value) -> Result<&str> {
    Ok(value
        .as_str()
        .filter(|id| is_id(id))
        .ok_or(Failure::TargetMismatch)?)
}

pub(crate) fn hash(bytes: &[u8]) -> String {
    digest(&SHA256, bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn request_key() -> String {
    Uuid::new_v4().to_string()
}

impl Config {
    fn validate(&self) -> Result<()> {
        self.validate_target(true)
    }
    fn validate_target(&self, test: bool) -> Result<()> {
        let port = self
            .url
            .strip_prefix("http://127.0.0.1:")
            .and_then(|s| s.strip_suffix("/mcp"))
            .and_then(|s| s.parse::<u16>().ok())
            .filter(|port| *port > 0)
            .ok_or("Catalog requires an explicit IPv4 loopback /mcp URL")?;
        let test_name = |name: &str| {
            (!test || (name.starts_with("test-") && name.len() >= 6))
                && (1..=96).contains(&name.len())
                && name.as_bytes()[0].is_ascii_alphanumeric()
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
        };
        if self.url != format!("http://127.0.0.1:{port}/mcp")
            || !test_name(&self.subject)
            || !test_name(&self.device)
            || self.job.as_deref().is_some_and(|job| !is_id(job))
            || !(32..=512).contains(&self.token.len())
            || !self
                .token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-._~+/=".contains(&b))
        {
            return Err("invalid Catalog test configuration".into());
        }
        Ok(())
    }

    fn once(&self, now: impl Fn() -> SystemTime) -> Result<Option<String>> {
        self.validate()?;
        let journal = Journal::open(self)?;
        let mut pending = journal
            .read::<Pending>(PENDING)?
            .unwrap_or_else(|| Pending {
                job_filter: self.job.clone(),
                request_key: request_key(),
                phase: Phase::Claim,
            });
        if pending.job_filter != self.job {
            return Err("pending Catalog job filter changed".into());
        }
        // Each transition is durable before its write. A lost reply leaves
        // pending.json untouched for the next invocation, including the key.
        // Bound this one-shot process even if every renewed lease is too
        // short to finish the reads. Preserve the last durable stage.
        for _ in 0..10 {
            journal.write(PENDING, &pending)?;
            let next = self.advance(&journal, &pending, &now);
            match next {
                Ok(Some(phase)) => {
                    if matches!(phase, Phase::Renew(_) | Phase::Deliver { .. }) {
                        pending.request_key = request_key();
                    }
                    pending.phase = phase;
                }
                Ok(None) => {
                    if let Phase::Verify { claim, .. } = pending.phase {
                        journal.finish(Some("confirmed"))?;
                        return Ok(Some(claim.job_id));
                    }
                    journal.finish(None)?;
                    return Ok(None);
                }
                Err(err) => {
                    if matches!(
                        err.downcast_ref::<Failure>(),
                        Some(Failure::LostLease | Failure::TargetMismatch | Failure::InvalidVideo)
                    ) {
                        journal.finish(Some("quarantined"))?;
                    }
                    return Err(err);
                }
            }
        }
        Err("Catalog lease renewal budget exhausted".into())
    }

    fn advance(
        &self,
        journal: &Journal,
        pending: &Pending,
        now: &impl Fn() -> SystemTime,
    ) -> Result<Option<Phase>> {
        let key = Some(pending.request_key.as_str());
        let next = match &pending.phase {
            Phase::Claim => {
                let mut input = json!({"binding": format!("pull:{}",self.device)});
                if let Some(id) = &self.job {
                    input["job_id"] = json!(id);
                }
                let data = self.call("claim_job_step", input, key)?;
                if data.is_null() {
                    return Ok(None);
                }
                let claim: Claim =
                    serde_json::from_value(data).map_err(|_| Failure::TargetMismatch)?;
                claim.validate(self, journal)?;
                Phase::Copy(claim)
            }
            Phase::Renew(previous) => {
                previous.validate(self, journal)?;
                let data = self.call("renew_job_step", previous.key(), key)?;
                let renewed: Claim =
                    serde_json::from_value(data).map_err(|_| Failure::TargetMismatch)?;
                if renewed.key() != previous.key()
                    || renewed.reconcile != previous.reconcile
                    || renewed.remaining(now())? < Duration::from_secs(30)
                {
                    return Err(Box::new(Failure::LostLease));
                }
                renewed.validate(self, journal)?;
                Phase::Copy(renewed)
            }
            Phase::Copy(claim) => {
                claim.validate(self, journal)?;
                if claim.remaining(now())? < Duration::from_secs(30) {
                    return Ok(Some(Phase::Renew(claim.clone())));
                }
                // Reconcile against the original operation on every delivery,
                // including when the previous owner never saved a response.
                let job = self.call("get_job", json!({"job_id":claim.job_id}), None)?;
                if job["status"] != "running" || claim.step(&job)?["status"] != "running" {
                    return Err(Box::new(Failure::LostLease));
                }
                claim.remaining(now())?;
                let (content, sha256) = self.image(claim.source()?)?;
                claim.pin(journal, "input", &sha256)?;
                if claim.remaining(now())? < Duration::from_secs(30) {
                    return Ok(Some(Phase::Renew(claim.clone())));
                }
                Phase::Deliver {
                    claim: claim.clone(),
                    content,
                    sha256,
                }
            }
            Phase::Deliver {
                claim,
                content,
                sha256,
            } => {
                claim.validate(self, journal)?;
                claim.pin(journal, "input", sha256)?;
                if hash(&STANDARD.decode(content)?) != *sha256 {
                    return Err(Box::new(Failure::TargetMismatch));
                }
                // Even after lease expiry only the original key and bytes can
                // retrieve a prior receipt. Catalog checks it before the lease.
                let mut receipt = claim.key();
                receipt["content_base64"] = json!(content);
                let job = self.call("complete_job_step", receipt, key)?;
                Phase::Verify {
                    claim: claim.clone(),
                    output: claim.output(&job)?,
                    sha256: sha256.clone(),
                }
            }
            Phase::Verify {
                claim,
                output,
                sha256,
            } => {
                let job = self.call("get_job", json!({"job_id":claim.job_id}), None)?;
                claim.validate(self, journal)?;
                claim.pin(journal, "input", sha256)?;
                if claim.output(&job)? != *output || self.image(output)?.1 != *sha256 {
                    return Err(Box::new(Failure::TargetMismatch));
                }
                return Ok(None);
            }
        };
        Ok(Some(next))
    }

    fn image(&self, id: &str) -> Result<(String, String)> {
        let data = self.call(
            "get_resource",
            json!({"resource_id":id, "include_content":true}),
            None,
        )?;
        Self::validate_image(id, &data)
    }
    fn validate_image(id: &str, data: &Value) -> Result<(String, String)> {
        let encoded = data["content_base64"]
            .as_str()
            .filter(|s| s.len() <= 1_398_104)
            .ok_or(Failure::TargetMismatch)?;
        let bytes = STANDARD
            .decode(encoded)
            .map_err(|_| Failure::TargetMismatch)?;
        let sha256 = hash(&bytes);
        if bytes.len() > 1 << 20
            || data["resource_id"] != id
            || data["size"] != bytes.len()
            || data["sha256"] != sha256
        {
            return Err(Box::new(Failure::TargetMismatch));
        }
        let reader = ImageReader::new(Cursor::new(&bytes)).with_guessed_format()?;
        let format = reader.format().ok_or(Failure::TargetMismatch)?;
        if !matches!(
            format,
            ImageFormat::Gif | ImageFormat::Jpeg | ImageFormat::Png
        ) || data["mime_type"] != format.to_mime_type()
        {
            return Err(Box::new(Failure::TargetMismatch));
        }
        let (width, height) = reader
            .into_dimensions()
            .map_err(|_| Failure::TargetMismatch)?;
        if !(1..=12_000_000).contains(&(u64::from(width) * u64::from(height))) {
            return Err(Box::new(Failure::TargetMismatch));
        }
        image::load_from_memory_with_format(&bytes, format).map_err(|_| Failure::TargetMismatch)?;
        Ok((encoded.to_owned(), sha256))
    }
}
