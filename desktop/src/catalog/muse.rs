//! Dedicated, opt-in queue. Only an operator can select a browser profile.
//! Persist before the first website action. Recovery never clicks Send twice.
use super::*;
use std::{fs, thread, time::Instant};

#[derive(Serialize, Deserialize)]
enum State {
    Claim(String),
    Intent {
        lease: Value,
    },
    Paused {
        lease: Value,
        reason: String,
        key: String,
    },
    File {
        lease: Value,
        digest: String,
        key: String,
    },
    Complete {
        receipt: Value,
        key: String,
    },
}

pub(crate) fn run(once: bool) -> Result<()> {
    let profile = env::var("MEDIA_MUSE_PROFILE")?;
    if profile.len() != 32
        || !profile.bytes().all(|v| v.is_ascii_hexdigit())
        || env::var("MEDIA_MUSE_AUTO").as_deref() != Ok("free-only")
    {
        return Err(
            "set MEDIA_MUSE_PROFILE and explicitly enable MEDIA_MUSE_AUTO=free-only".into(),
        );
    }
    let config = Config {
        url: env::var("MEDIA_CATALOG_URL")?,
        token: env::var("CATALOG_WORKER_TOKEN").map_err(|_| "missing worker token")?,
        subject: profile.clone(),
        device: env::var("MEDIA_CATALOG_DEVICE")?,
        dir: env::var("MEDIA_CATALOG_STATE_DIR")?.into(),
        job: env::var("MEDIA_CATALOG_JOB_ID").ok(),
    };
    config.validate_target(false)?;
    let journal = Journal::open(&config)?;
    loop {
        let done = match config.run_muse(&journal, &profile) {
            Ok(done) => done,
            Err(e)
                if !once
                    && config.job.is_none()
                    && matches!(
                        e.downcast_ref::<Failure>(),
                        Some(Failure::Disconnected | Failure::LostLease)
                    ) =>
            {
                eprintln!("Muse Worker: {e}");
                false
            }
            Err(e) => return Err(e),
        };
        if once || config.job.is_some() {
            return Ok(());
        }
        if !done {
            thread::sleep(Duration::from_secs(8));
        }
    }
}

fn stamp(lease: &Value) -> Result<Value> {
    Ok(json!({"job_id":canonical_id(&lease["job_id"])?,
        "operation_id":canonical_id(&lease["operation_id"])?,
        "lease_id":canonical_id(&lease["lease_id"])?}))
}

// Stable across lease replacement, independent of the MCP request key.
fn marker(lease: &Value) -> Result<String> {
    let operation = canonical_id(&lease["operation_id"])?;
    Ok(format!("MD-{}", &hash(operation.as_bytes())[..32]))
}

fn ordered(claim: &Value, device: &str) -> Result<Vec<String>> {
    let node = &claim["node"];
    if node["binding"] != format!("pull:{device}")
        || node["capability"] != "muse.video"
        || node["key"] != "invoke"
        || node["prompt"]
            .as_str()
            .is_none_or(|s| s.trim().is_empty() || s.chars().count() > 7500)
    {
        return Err(Box::new(Failure::TargetMismatch));
    }
    canonical_id(&node["video_definition_id"])?;
    canonical_id(&node["definition_id"])?;
    let inputs = claim["inputs"]
        .as_object()
        .filter(|m| (2..=8).contains(&m.len()))
        .ok_or(Failure::TargetMismatch)?;
    (1..=inputs.len())
        .map(|i| Ok(canonical_id(&claim["inputs"][format!("image_{i:02}")])?.to_owned()))
        .collect()
}

impl Config {
    fn renew_muse(&self, lease: &Value) -> Result<()> {
        let reply = self.call("renew_job_step", lease.clone(), Some(&request_key()))?;
        if stamp(&reply)? != *lease
            || reply["node"]["binding"] != format!("pull:{}", self.device)
            || reply["node"]["capability"] != "muse.video"
        {
            return Err(Box::new(Failure::TargetMismatch));
        }
        Ok(())
    }
    fn run_muse(&self, j: &Journal, profile: &str) -> Result<bool> {
        let pending = j
            .read::<State>(PENDING)?
            .unwrap_or_else(|| State::Claim(request_key()));
        let result = self.resume_muse(j, profile, pending);
        if let Err(err) = &result
            && matches!(err.downcast_ref::<Failure>(), Some(Failure::LostLease))
        {
            j.finish(Some("expired"))?;
        }
        result
    }
    fn resume_muse(&self, j: &Journal, profile: &str, state: State) -> Result<bool> {
        let mut state = state;
        let initial = match &state {
            State::Claim(_) => None,
            State::Complete { receipt, .. } => Some(receipt),
            State::Paused { lease, .. } | State::Intent { lease } | State::File { lease, .. } => {
                Some(lease)
            }
        };
        if let (Some(lease), Some(job)) = (initial, self.job.as_ref())
            && lease["job_id"] != *job
        {
            return Err(Box::new(Failure::TargetMismatch));
        }
        loop {
            j.write(PENDING, &state)?;
            state = match state {
                State::Claim(key) => {
                    let mut q = json!({"binding":format!("pull:{}",self.device)});
                    if let Some(job) = &self.job {
                        q["job_id"] = json!(job)
                    }
                    let c = self.call("claim_job_step", q, Some(&key))?;
                    if c.is_null() {
                        j.finish(None)?;
                        return Ok(false);
                    }
                    let lease = stamp(&c)?;
                    if self.job.as_ref().is_some_and(|id| lease["job_id"] != *id) {
                        return Err(Box::new(Failure::TargetMismatch));
                    }
                    let ids = ordered(&c, &self.device)?;
                    if c["reconcile"] != false {
                        State::Intent { lease }
                    } else {
                        let mut images = vec![];
                        for (i, id) in ids.iter().enumerate() {
                            let data = self.call(
                                "get_resource",
                                json!({"resource_id":id,"include_content":true,"lease":lease}),
                                None,
                            )?;
                            let (encoded, _) = Self::validate_image(id, &data)?;
                            let ext = match data["mime_type"].as_str() {
                                Some("image/jpeg") => "jpg",
                                Some("image/png") => "png",
                                _ => return Err(Box::new(Failure::TargetMismatch)),
                            };
                            if data["definition_id"] != c["node"]["definition_id"] {
                                return Err(Box::new(Failure::TargetMismatch));
                            }
                            images.push(json!({
                                "type":data["mime_type"],
                                "name":format!("reference-{:02}.{ext}", i+1),
                                "data":encoded
                            }));
                        }
                        self.renew_muse(&lease)?;
                        j.write(
                            PENDING,
                            &State::Intent {
                                lease: lease.clone(),
                            },
                        )?;
                        let mut beat = Instant::now();
                        let mut error = None;
                        let marker = marker(&lease)?;
                        let render = crate::browsers::muse::render(
                            profile,
                            &marker,
                            images,
                            c["node"]["prompt"]
                                .as_str()
                                .ok_or(Failure::TargetMismatch)?,
                            |force| {
                                if force || beat.elapsed() > Duration::from_secs(15) {
                                    if let Err(err) = self.renew_muse(&lease) {
                                        error = Some(err);
                                        return false;
                                    }
                                    beat = Instant::now();
                                }
                                true
                            },
                        );
                        if let Some(e) = error {
                            return Err(e);
                        }
                        match render {
                            Err(reason) => State::Paused {
                                lease,
                                reason: reason.to_owned(),
                                key: request_key(),
                            },
                            Ok(video) => {
                                let digest = hash(&video);
                                let key = request_key();
                                let path = self.dir.join(format!("{key}-{digest}.mp4"));
                                let mut f = fs::OpenOptions::new()
                                    .write(true)
                                    .create_new(true)
                                    .open(path)?;
                                use std::io::Write;
                                f.write_all(&video)?;
                                f.sync_all()?;
                                State::File { lease, digest, key }
                            }
                        }
                    }
                }
                State::Intent { lease } => State::Paused {
                    lease,
                    reason: "result_unknown".into(),
                    key: request_key(),
                },
                State::Paused {
                    mut lease,
                    reason,
                    key,
                } => {
                    lease["reason"] = json!(reason);
                    let reply = self.call("pause_job_step", lease.clone(), Some(&key))?;
                    if reply["job_id"] != lease["job_id"] || reply["status"] != "paused" {
                        return Err(Box::new(Failure::TargetMismatch));
                    }
                    j.finish(Some("paused"))?;
                    println!("Muse job {} paused ({reason})", reply["job_id"]);
                    return Ok(true);
                }
                State::File {
                    mut lease,
                    digest,
                    key,
                } => {
                    if digest.len() != 64 || !digest.bytes().all(|c| c.is_ascii_hexdigit()) {
                        return Err(Box::new(Failure::TargetMismatch));
                    }
                    if !is_id(&key) {
                        return Err(Box::new(Failure::TargetMismatch));
                    }
                    let video = fs::read(self.dir.join(format!("{key}-{digest}.mp4")))?;
                    if hash(&video) != digest {
                        return Err(Box::new(Failure::TargetMismatch));
                    }
                    let parts = video.chunks(524288);
                    let count = parts.len();
                    let mut beat = Instant::now();
                    self.renew_muse(&lease)?;
                    for (index, part) in parts.enumerate() {
                        if beat.elapsed() > Duration::from_secs(15) {
                            self.renew_muse(&lease)?;
                            beat = Instant::now()
                        }
                        let mut input = lease.clone();
                        input["index"] = json!(index);
                        input["content_base64"] = json!(STANDARD.encode(part));
                        let response = self.call(
                            "stage_job_video_part",
                            input,
                            Some(&format!("{key}-{index}")),
                        )?;
                        if response != index {
                            return Err(Box::new(Failure::TargetMismatch));
                        }
                    }
                    lease["video"] = json!({"parts":count,"sha256":digest});
                    State::Complete {
                        receipt: lease,
                        key,
                    }
                }
                State::Complete { receipt, key } => {
                    if !is_id(&key) {
                        return Err(Box::new(Failure::TargetMismatch));
                    }
                    let out = match self.call("complete_job_step", receipt.clone(), Some(&key)) {
                        Ok(out) => out,
                        Err(e)
                            if matches!(
                                e.downcast_ref::<Failure>(),
                                Some(Failure::InvalidVideo)
                            ) =>
                        {
                            state = State::Paused {
                                lease: stamp(&receipt)?,
                                reason: "delivery_unknown".into(),
                                key: request_key(),
                            };
                            continue;
                        }
                        Err(e) => return Err(e),
                    };
                    if out["job_id"] != receipt["job_id"]
                        || out["status"] != "succeeded"
                        || out["steps"][0]["operation_id"] != receipt["operation_id"]
                    {
                        return Err(Box::new(Failure::TargetMismatch));
                    }
                    let resource = canonical_id(&out["outputs"]["video"])?;
                    j.finish(Some("delivered"))?;
                    println!(
                        "Muse job {} succeeded, video resource {resource}",
                        out["job_id"]
                    );
                    if let Some(digest) = receipt["video"]["sha256"]
                        .as_str()
                        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                    {
                        fs::remove_file(self.dir.join(format!("{key}-{digest}.mp4")))?;
                    }
                    return Ok(true);
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::tests::{Reply, fixture, item};
    const JOB: &str = "11111111-1111-4111-8111-111111111111";
    const A: &str = "44444444-4444-4444-8444-444444444444";
    const B: &str = "55555555-5555-4555-8555-555555555555";

    fn claim() -> Value {
        json!({"job_id":JOB, "lease_id":A, "operation_id":B, "reconcile":true,
            "node":{"definition_id":A,"video_definition_id":B,"key":"invoke","capability":"muse.video","binding":"pull:test-local","prompt":"two shapes"},
            "inputs":{"image_02":B,"image_01":A}})
    }

    #[test]
    fn input_order_requires_contiguous_ports_and_pinned_queue() -> Result<()> {
        let mut c = claim();
        assert_eq!(ordered(&c, "test-local")?, [A, B]);
        assert!(ordered(&c, "other").is_err());
        c["inputs"] = json!({"image_01":A,"image_03":B});
        assert!(ordered(&c, "test-local").is_err());
        let original = marker(&c)?;
        c["lease_id"] = json!(JOB);
        assert_eq!(marker(&c)?, original);
        Ok(())
    }

    #[test]
    fn redelivery_never_repeats_generation() -> Result<()> {
        let calls = fixture(
            vec![
                Reply::Data(claim()),
                Reply::Data(json!({"job_id":JOB,"status":"paused"})),
            ],
            |c| {
                let journal = Journal::open(c)?;
                assert!(c.run_muse(&journal, &c.subject)?);
                Ok(())
            },
        )?;
        assert_eq!(calls[1]["name"], "pause_job_step");
        assert_eq!(item(&calls[1])["input"]["reason"], "result_unknown");
        Ok(())
    }

    #[test]
    fn lost_response_only_replays_receipt() -> Result<()> {
        let calls = fixture(
            vec![
                Reply::Data(claim()),
                Reply::Disconnect,
                Reply::Data(claim()),
                Reply::Data(json!(0)),
                Reply::Disconnect,
                Reply::Data(
                    json!({"job_id":JOB,"status":"succeeded","steps":[{"operation_id":B}],"outputs":{"video":A}}),
                ),
            ],
            |c| {
                let journal = Journal::open(c)?;
                let lease = stamp(&claim())?;
                let digest = hash(b"buffer");
                let key = request_key();
                fs::write(c.dir.join(format!("{key}-{digest}.mp4")), b"buffer")?;
                journal.write(PENDING, &State::File { lease, digest, key })?;
                assert!(c.run_muse(&journal, &c.subject).is_err());
                assert!(c.run_muse(&journal, &c.subject).is_err());
                assert!(c.run_muse(&journal, &c.subject)?);
                Ok(())
            },
        )?;
        assert_eq!(calls[1]["name"], "stage_job_video_part");
        assert_eq!(calls[1], calls[3]);
        assert_eq!(calls[4]["name"], "complete_job_step");
        assert_eq!(calls[4], calls[5]);
        Ok(())
    }
}
