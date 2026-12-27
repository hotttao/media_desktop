use account_domain::Change;
pub use account_domain::{
    Error, ErrorKind, Evidence, Observation, Repository, SiteAccount, valid_subject, validate_id,
    validate_site,
};
use std::sync::Arc;

#[derive(Clone)]
pub struct AccountService(Arc<dyn Repository>);

impl AccountService {
    pub fn new(repo: Arc<dyn Repository>) -> Self {
        Self(repo)
    }

    pub fn running(&self, profile: &str, session: &str) -> Result<(), Error> {
        validate_id(profile)?;
        validate_id(session)?;
        self.0.running(profile, session)
    }

    pub fn get(&self, id: &str) -> Result<SiteAccount, Error> {
        validate_id(id)?;
        self.0.get(id)
    }

    pub fn list(&self, profile: &str) -> Result<Vec<SiteAccount>, Error> {
        validate_id(profile)?;
        self.0.list(profile)
    }

    pub fn bind(
        &self,
        id: &str,
        profile: &str,
        session: &str,
        site: &str,
        subject: &str,
        at_ms: i64,
    ) -> Result<SiteAccount, Error> {
        validate_id(id)?;
        validate_id(profile)?;
        validate_id(session)?;
        validate_site(site)?;
        if !valid_subject(subject) || at_ms <= 0 {
            return Err(ErrorKind::Invalid.into());
        }
        let account = SiteAccount {
            account_id: id.into(),
            profile_id: profile.into(),
            site_key: site.into(),
            revision: 1,
            revoked: false,
            observed_session_id: session.into(),
            last_observation: Observation::Matched,
            observed_at_ms: at_ms,
        };
        self.0.insert(&account, subject)?;
        Ok(account)
    }

    pub fn verify(
        &self,
        id: &str,
        expected: i64,
        session: &str,
        evidence: Evidence,
        at_ms: i64,
    ) -> Result<SiteAccount, Error> {
        validate_target(id, expected)?;
        validate_id(session)?;
        self.0.change(
            id,
            expected,
            Change::Verify {
                evidence,
                session_id: session.to_owned(),
                at_ms,
            },
        )
    }

    pub fn unbind(&self, id: &str, expected: i64) -> Result<SiteAccount, Error> {
        validate_target(id, expected)?;
        self.0.change(id, expected, Change::Unbind)
    }
}

fn validate_target(id: &str, expected: i64) -> Result<(), Error> {
    validate_id(id)?;
    if expected <= 0 {
        return Err(ErrorKind::Invalid.into());
    }
    Ok(())
}
