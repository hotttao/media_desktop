//! Isolated E1–E4 protocol. No production site or platform adapter is installed.
use action_readiness::Facts;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Storage,
    Conflict,
    Busy,
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub struct Key {
    pub binding_id: String,
    pub invocation_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub struct Target {
    pub principal: String,
    pub profile: String,
    pub account: String,
    pub site: String,
    pub proxy: String,
    pub operation_version: String,
    pub input_digest: String,
    pub required_media: Media,
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub struct Media {
    pub content_type: String,
    pub duration_ms: u64,
    pub width: u32,
    pub height: u32,
    pub first_frame_digest: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub struct Dispatch {
    pub dispatch_id: String,
    pub lease_id: String,
    pub request_key: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub struct Instance {
    pub run_id: String,
    pub principal: String,
    pub accepted_versions: Vec<String>,
    pub slots: u32,
}

#[derive(Clone)]
pub struct Claim {
    pub instance: Instance,
    pub key: Key,
    pub target: Target,
    pub dispatch: Dispatch,
    pub reconcile: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub struct Artifact {
    pub operation_ref: String,
    pub media: Media,
    pub object_ref: String,
    pub digest: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub enum ResultBody {
    Rejected,
    Completed(Artifact),
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub struct Receipt {
    pub key: Key,
    pub dispatch: Dispatch,
    pub body: ResultBody,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub enum Delivery {
    Pending,
    Confirmed,
    Quarantined,
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub enum Stage {
    Intent,
    NotSubmitted,
    Uncertain,
    Accepted(String),
    Resolved(ResultBody),
    Receipt(Receipt, Delivery),
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub struct Record {
    pub instance: Instance,
    pub key: Key,
    pub target: Target,
    pub original: Dispatch,
    pub stage: Stage,
}

pub trait Journal {
    type Slot;
    /// Exclusive across sites on one profile. Drop the guard before delivery.
    fn acquire(&self, profile: &str) -> Result<Self::Slot, Error>;
    fn read(&self, key: &Key) -> Result<Option<Record>, Error>;
    /// E1 is atomic. A duplicate or a conflicting unresolved target must fail.
    fn insert(&self, record: &Record) -> Result<(), Error>;
    /// Compare the previous durable record before changing its stage.
    fn replace(&self, previous: &Record, next: &Stage) -> Result<(), Error>;
}

pub enum Submission {
    Accepted(String),
    Rejected,
    Uncertain,
}

pub struct Proof {
    pub key: Key,
    pub target: Target,
    pub artifact: Artifact,
}

pub enum Lookup {
    /// Proof of ownership must cover the exact original binding, target and input.
    Found(Box<Proof>),
    Pending,
    Unknown,
}

pub enum Ack {
    Confirmed(Box<Receipt>),
    Lost,
    Rejected,
}

pub trait Ports {
    fn facts(&mut self, claim: &Claim) -> Facts;
    fn upload(&mut self, claim: &Claim) -> bool;
    fn submit(&mut self, claim: &Claim) -> Submission;
    fn lookup(&mut self, claim: &Claim, operation_ref: Option<&str>) -> Lookup;
    fn deliver(&mut self, receipt: &Receipt) -> Ack;
}

#[derive(Debug, Eq, PartialEq)]
pub enum Outcome {
    Blocked,
    ManualReview,
    Waiting,
    Delivery(Delivery),
}

fn advance(journal: &impl Journal, record: &mut Record, stage: Stage) -> Result<(), Error> {
    journal.replace(record, &stage)?;
    record.stage = stage;
    Ok(())
}

/// One authorized pass. Lease renewal, status checks and any cancellation must
/// be reflected by the port on each fresh read, including during recovery.
pub fn execute(
    journal: &impl Journal,
    ports: &mut impl Ports,
    claim: &Claim,
) -> Result<Outcome, Error> {
    if claim.instance.principal != claim.target.principal
        || claim.instance.run_id.is_empty()
        || [
            &claim.target.principal,
            &claim.key.binding_id,
            &claim.key.invocation_id,
            &claim.target.profile,
            &claim.target.account,
            &claim.target.site,
            &claim.target.proxy,
            &claim.target.operation_version,
            &claim.target.input_digest,
            &claim.dispatch.dispatch_id,
            &claim.dispatch.lease_id,
            &claim.dispatch.request_key,
        ]
        .iter()
        .any(|s| s.trim().is_empty())
    {
        return Ok(Outcome::Blocked);
    }
    let saved = journal.read(&claim.key)?;
    if let Some(existing) = saved.as_ref() {
        if existing.target != claim.target {
            if let Stage::Receipt(receipt, Delivery::Pending) = &existing.stage
                && receipt.dispatch == claim.dispatch
            {
                journal.replace(
                    existing,
                    &Stage::Receipt(receipt.clone(), Delivery::Quarantined),
                )?;
            }
            return Err(Error::Conflict);
        }
        if matches!(existing.stage, Stage::Receipt(..) | Stage::Resolved(_)) {
            return deliver(journal, ports, claim, existing.clone());
        }
        if existing.stage == Stage::NotSubmitted {
            return Ok(Outcome::Blocked);
        }
    }
    if claim.instance.slots == 0
        || !claim
            .instance
            .accepted_versions
            .contains(&claim.target.operation_version)
    {
        return Ok(Outcome::Blocked);
    }
    let slot = journal.acquire(&claim.target.profile)?;
    let mut record = if let Some(record) = saved {
        // No prior record can confer submission rights, even after a crash
        // between committing E1 and sending the first byte.
        record
    } else {
        if claim.reconcile {
            return Ok(Outcome::ManualReview);
        }
        if !ports.facts(claim).submission_allowed() {
            return Ok(Outcome::Blocked);
        }
        let mut row = Record {
            instance: claim.instance.clone(),
            key: claim.key.clone(),
            target: claim.target.clone(),
            original: claim.dispatch.clone(),
            stage: Stage::Intent,
        };
        journal.insert(&row)?;
        if !ports.facts(claim).submission_allowed()
            || !ports.upload(claim)
            || !ports.facts(claim).submission_allowed()
        {
            advance(journal, &mut row, Stage::NotSubmitted)?;
            return Ok(Outcome::Blocked);
        }
        let stage = match ports.submit(claim) {
            Submission::Accepted(reference) if !reference.is_empty() => Stage::Accepted(reference),
            Submission::Rejected => Stage::Resolved(ResultBody::Rejected),
            Submission::Uncertain | Submission::Accepted(_) => Stage::Uncertain,
        };
        advance(journal, &mut row, stage)?;
        if row.stage == Stage::Uncertain {
            return Ok(Outcome::ManualReview);
        }
        row
    };

    if !matches!(record.stage, Stage::Resolved(_)) {
        if !ports.facts(claim).lookup_allowed() {
            return Ok(Outcome::ManualReview);
        }
        let operation = match &record.stage {
            Stage::Accepted(reference) => Some(reference.as_str()),
            _ => None,
        };
        match ports.lookup(claim, operation) {
            Lookup::Found(proof)
                if proof.key == record.key
                    && proof.target == record.target
                    && proof.artifact.media == record.target.required_media
                    && !proof.artifact.operation_ref.is_empty()
                    && operation.is_none_or(|id| id == proof.artifact.operation_ref)
                    && !proof.artifact.object_ref.is_empty()
                    && !proof.artifact.digest.is_empty() =>
            {
                advance(
                    journal,
                    &mut record,
                    Stage::Resolved(ResultBody::Completed(proof.artifact)),
                )?;
            }
            Lookup::Pending => return Ok(Outcome::Waiting),
            _ => return Ok(Outcome::ManualReview),
        }
    }
    drop(slot);
    deliver(journal, ports, claim, record)
}

fn deliver(
    journal: &impl Journal,
    ports: &mut impl Ports,
    claim: &Claim,
    mut record: Record,
) -> Result<Outcome, Error> {
    if let Stage::Resolved(body) = &record.stage {
        // This harness has no grant for reassigning an earlier dispatch.
        if record.original != claim.dispatch {
            return Err(Error::Conflict);
        }
        let receipt = Receipt {
            key: record.key.clone(),
            dispatch: record.original.clone(),
            body: body.clone(),
        };
        advance(
            journal,
            &mut record,
            Stage::Receipt(receipt, Delivery::Pending),
        )?;
    }
    let Stage::Receipt(receipt, status) = &record.stage else {
        return Err(Error::Conflict);
    };
    if receipt.dispatch != claim.dispatch {
        return Err(Error::Conflict);
    }
    if *status != Delivery::Pending {
        return Ok(Outcome::Delivery(*status));
    }
    let outcome = if !ports.facts(claim).delivery_allowed() {
        Delivery::Quarantined
    } else {
        match ports.deliver(receipt) {
            Ack::Confirmed(confirmed) if *confirmed == *receipt => Delivery::Confirmed,
            Ack::Lost => return Ok(Outcome::Delivery(Delivery::Pending)),
            _ => Delivery::Quarantined,
        }
    };
    journal.replace(&record, &Stage::Receipt(receipt.clone(), outcome))?;
    Ok(Outcome::Delivery(outcome))
}
