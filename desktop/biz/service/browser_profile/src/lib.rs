use std::sync::Arc;

use profile_domain::{Change, Settings, validate_id};
pub use profile_domain::{Error, ErrorKind, Phase, Profile, Proxy, Repository, validate_node_ref};

#[derive(Clone)]
pub struct ProfileService {
    repo: Arc<dyn Repository>,
    nodes: Vec<String>,
}

impl ProfileService {
    pub fn new(repo: Arc<dyn Repository>, nodes: Vec<String>) -> Self {
        Self { repo, nodes }
    }

    pub fn create(&self, id: &str, name: &str, proxy: Proxy) -> Result<Profile, Error> {
        let profile = Profile::new(id, Settings::new(name, proxy, &self.nodes)?)?;
        self.repo.insert(&profile)?;
        Ok(profile)
    }

    pub fn get(&self, id: &str) -> Result<Profile, Error> {
        validate_id(id)?;
        self.repo.get(id)
    }

    pub fn list(&self) -> Result<Vec<Profile>, Error> {
        self.repo.list()
    }

    pub fn update(
        &self,
        id: &str,
        expected: i64,
        name: &str,
        proxy: Proxy,
    ) -> Result<Profile, Error> {
        validate_target(id, expected)?;
        let settings = Settings::new(name, proxy, &self.nodes)?;
        self.repo.change(id, expected, Change::Replace(settings))
    }

    pub fn delete(&self, id: &str, expected: i64) -> Result<Profile, Error> {
        validate_target(id, expected)?;
        self.repo.change(id, expected, Change::Retire)
    }
}

fn validate_target(id: &str, expected: i64) -> Result<(), Error> {
    validate_id(id)?;
    if expected <= 0 {
        return Err(ErrorKind::Invalid.into());
    }
    Ok(())
}
