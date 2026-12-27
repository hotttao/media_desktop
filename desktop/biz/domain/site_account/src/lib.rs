//! Binding identity stays in storage. Only public observation facts leave the repository.
mod error;
pub use error::{Error, ErrorKind};

pub fn validate_id(id: &str) -> Result<(), Error> {
    if id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        Ok(())
    } else {
        Err(ErrorKind::Invalid.into())
    }
}

pub fn validate_site(site: &str) -> Result<(), Error> {
    if (1..=64).contains(&site.len())
        && site
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-'))
    {
        Ok(())
    } else {
        Err(ErrorKind::Invalid.into())
    }
}

pub fn valid_subject(subject: &str) -> bool {
    !subject.trim().is_empty() && !subject.contains('\0')
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Observation {
    Matched,
    SignedOut,
    Mismatch,
    Unknown,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct SiteAccount {
    pub account_id: String,
    pub profile_id: String,
    pub site_key: String,
    pub revision: i64,
    pub revoked: bool,
    pub observed_session_id: String,
    pub last_observation: Observation,
    pub observed_at_ms: i64,
}

pub enum Evidence {
    Subject(String),
    SignedOut,
    Unknown,
}

pub enum Change {
    Verify {
        evidence: Evidence,
        session_id: String,
        at_ms: i64,
    },
    Unbind,
}

impl SiteAccount {
    pub fn check_active(&self, expected: i64) -> Result<(), Error> {
        if expected < 1 {
            return Err(ErrorKind::Invalid.into());
        }
        if self.revision != expected {
            return Err(ErrorKind::Conflict.into());
        }
        if self.revoked {
            return Err(ErrorKind::Precondition.into());
        }
        Ok(())
    }

    pub fn apply(
        mut self,
        expected: i64,
        subject: &str,
        change: Change,
        pending: bool,
    ) -> Result<Self, Error> {
        self.check_active(expected)?;
        match change {
            Change::Verify {
                evidence,
                session_id,
                at_ms,
            } => {
                validate_id(&session_id)?;
                if at_ms <= 0 {
                    return Err(ErrorKind::Invalid.into());
                }
                self.last_observation = match evidence {
                    Evidence::Subject(actual) if !valid_subject(&actual) => Observation::Unknown,
                    Evidence::Subject(actual) if actual == subject => Observation::Matched,
                    Evidence::Subject(_) => Observation::Mismatch,
                    Evidence::SignedOut => Observation::SignedOut,
                    Evidence::Unknown => Observation::Unknown,
                };
                self.observed_session_id = session_id;
                self.observed_at_ms = at_ms;
            }
            Change::Unbind if pending => return Err(ErrorKind::Precondition.into()),
            Change::Unbind => self.revoked = true,
        }
        self.revision = self
            .revision
            .checked_add(1)
            .ok_or(ErrorKind::Precondition)?;
        Ok(self)
    }
}

pub trait Repository: Send + Sync {
    fn running(&self, profile: &str, session: &str) -> Result<(), Error>;
    fn get(&self, id: &str) -> Result<SiteAccount, Error>;
    fn list(&self, profile: &str) -> Result<Vec<SiteAccount>, Error>;
    fn insert(&self, account: &SiteAccount, subject: &str) -> Result<(), Error>;
    fn change(&self, id: &str, expected: i64, change: Change) -> Result<SiteAccount, Error>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_operation_prevents_revocation_and_unreliable_identity_is_unknown()
    -> Result<(), Error> {
        let target = SiteAccount {
            account_id: "a".repeat(32),
            profile_id: "b".repeat(32),
            site_key: "doubao".into(),
            revision: 1,
            revoked: false,
            observed_session_id: "c".repeat(32),
            last_observation: Observation::Matched,
            observed_at_ms: 1,
        };
        let pending = target.clone().apply(1, "target", Change::Unbind, true);
        assert!(matches!(pending,Err(err) if err.kind()==ErrorKind::Precondition));
        let change = Change::Verify {
            evidence: Evidence::Subject(" ".into()),
            session_id: "d".repeat(32),
            at_ms: 2,
        };
        let next = target.apply(1, "target", change, false)?;
        assert_eq!(next.last_observation, Observation::Unknown);
        assert_eq!(next.revision, 2);
        Ok(())
    }
}
